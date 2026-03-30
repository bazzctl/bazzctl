mod cli;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use clap::Parser;
use console::style;
use futures::stream::{FuturesUnordered, StreamExt};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use tracing::{error, info};
use uuid::Uuid;

use bazzctl::{compose, config, image, network, vm};
use cli::{Cli, Commands};
use compose::parser::{load_compose, topological_sort};
use compose::types::ParsedPort;
use config::{
    ensure_dir, ensure_ssh_keys, port_registry_path, project_name_from_compose,
    service_state_dir,
};
use network::PortRegistry;
use vm::cloudinit::{render_cloudinit, CloudInitData};
use vm::driver::Driver;
use vm::local::LocalDriver;
use vm::spec::{VmHandle, VmSpec, VmStatus};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Up { .. } => cmd_up(&cli.file).await,
        Commands::Down { volumes } => cmd_down(&cli.file, volumes).await,
        Commands::Ps => cmd_ps(&cli.file).await,
        Commands::Logs { service, follow } => cmd_logs(&cli.file, service, follow).await,
        Commands::Exec {
            service,
            vm,
            command,
        } => cmd_exec(&cli.file, &service, vm, &command).await,
        Commands::Build => cmd_build().await,
        Commands::Purge { force } => cmd_purge(force).await,
    }
}

async fn cmd_up(compose_path: &Path) -> Result<()> {
    let up_start = Instant::now();
    LocalDriver::check_prerequisites()?;

    let compose = load_compose(compose_path)?;
    let project = project_name_from_compose(compose_path)?;

    // Destroy existing VMs if re-running
    teardown_project(&project).await?;

    // Ensure base image (downloads + rebases to Bazzite on first run)
    if !image::is_cached()? {
        println!(
            "{} Building Bazzite base image (first run — this may take a while)...",
            style("→").cyan()
        );
    }
    let base_image = image::ensure_base_image(false).await?;

    // SSH keys
    let (_priv_key, pub_key_path) = ensure_ssh_keys()?;
    let ssh_pubkey = std::fs::read_to_string(&pub_key_path)
        .context("cannot read SSH public key")?;
    println!("{} SSH keys ready", style("✓").green());

    // Resolve boot order
    let waves = topological_sort(&compose)?;

    let driver = LocalDriver::new();
    let multi = MultiProgress::new();
    let spinner_style = ProgressStyle::default_spinner()
        .template("{spinner:.green} {msg}")
        .unwrap();

    let mut all_handles: Vec<VmHandle> = Vec::new();
    let mut had_failure = false;

    let registry_path = port_registry_path()?;
    let mut registry = PortRegistry::load(&registry_path)?;

    for wave in &waves {
        if wave.len() == 1 {
            let name = &wave[0];
            let service = &compose.services[name];
            let pb = multi.add(ProgressBar::new_spinner());
            pb.set_style(spinner_style.clone());
            pb.set_message(format!("Provisioning {name}..."));

            match provision_service(
                &driver, &project, name, service, &base_image, &ssh_pubkey,
                &mut registry, &registry_path,
            ).await {
                Ok(handle) => {
                    pb.finish_with_message(format!("{} {name}: running", style("✓").green()));
                    all_handles.push(handle);
                }
                Err(e) => {
                    pb.finish_with_message(format!("{} {name}: FAILED — {e}", style("✗").red()));
                    error!(service = name, error = %e, "provisioning failed");
                    had_failure = true;
                }
            }
        } else {
            let mut futures = FuturesUnordered::new();

            for name in wave {
                let service = &compose.services[name];
                let pb = multi.add(ProgressBar::new_spinner());
                pb.set_style(spinner_style.clone());
                pb.set_message(format!("Provisioning {name}..."));

                let ssh_port = registry.allocate(&project, name, std::process::id())?;
                info!(service = name, ssh_port, "allocated SSH port (concurrent)");
                registry.save(&registry_path)?;

                let name = name.clone();
                let base_image = base_image.clone();
                let ssh_pubkey = ssh_pubkey.clone();
                let project = project.clone();
                let service = service.clone();

                futures.push(async move {
                    let result = provision_service_with_port(
                        &LocalDriver::new(), &project, &name, &service,
                        &base_image, &ssh_pubkey, ssh_port,
                    ).await;
                    (name, result, pb)
                });
            }

            while let Some((name, result, pb)) = futures.next().await {
                match result {
                    Ok(handle) => {
                        pb.finish_with_message(format!("{} {name}: running", style("✓").green()));
                        all_handles.push(handle);
                    }
                    Err(e) => {
                        pb.finish_with_message(format!("{} {name}: FAILED — {e}", style("✗").red()));
                        error!(service = name, error = %e, "provisioning failed");
                        had_failure = true;
                    }
                }
            }
        }
    }

    println!();
    print_status_table(&all_handles);
    let running = all_handles.len();
    let total = compose.services.len();
    let elapsed = up_start.elapsed().as_secs_f64();
    if had_failure {
        println!(
            "\n{running} of {total} services running in {elapsed:.1}s. {}",
            style("Some services failed to provision.").red()
        );
        std::process::exit(1);
    } else {
        println!("\n{} {running} services running in {elapsed:.1}s", style("✓").green());
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn provision_service(
    driver: &LocalDriver, project: &str, name: &str,
    service: &compose::types::Service, base_image: &Path,
    ssh_pubkey: &str, registry: &mut PortRegistry, registry_path: &Path,
) -> Result<VmHandle> {
    let ssh_port = registry.allocate(project, name, std::process::id())?;
    info!(service = name, ssh_port, "allocated SSH port");
    registry.save(registry_path)?;
    provision_service_with_port(driver, project, name, service, base_image, ssh_pubkey, ssh_port).await
}

async fn provision_service_with_port(
    driver: &LocalDriver, project: &str, name: &str,
    service: &compose::types::Service, base_image: &Path,
    ssh_pubkey: &str, ssh_port: u16,
) -> Result<VmHandle> {
    let state_dir = service_state_dir(project, name)?;
    ensure_dir(&state_dir)?;

    let mut ci_data = CloudInitData::from_service(
        &Uuid::new_v4().to_string(), name, service, ssh_pubkey,
    )?;

    // Resolve volume source files: if a volume source is a relative path and the
    // file exists on the host, embed it as a cloud-init extra_file on the VM and
    // rewrite the volume source to point to /etc/bazzctl/<filename>.
    for vol in &mut ci_data.volumes {
        let src = vol.host_path.to_string_lossy().to_string();
        if !src.starts_with('/') {
            let host_path = std::env::current_dir()?.join(&src);
            if host_path.is_file() {
                let content = std::fs::read(&host_path)
                    .with_context(|| format!("cannot read volume source: {}", host_path.display()))?;
                let filename = host_path.file_name().unwrap().to_string_lossy();
                let vm_path = format!("/etc/bazzctl/{filename}");
                ci_data.extra_files.push(vm::cloudinit::ExtraFile {
                    path: vm_path.clone(),
                    permissions: "0644".to_string(),
                    content,
                });
                vol.host_path = PathBuf::from(&vm_path);
            }
        }
    }

    let template_dir = std::env::current_dir()?.join("cloud-init");
    let iso_path = render_cloudinit(&ci_data, &template_dir, &state_dir)?;

    let ports = ParsedPort::parse_all(&service.ports)?;

    let spec = VmSpec {
        id: Uuid::new_v4(),
        name: name.to_string(),
        vcpus: 2,
        memory_mb: 4096,
        disk_gb: 20,
        base_image: base_image.to_path_buf(),
        cloudinit_iso: iso_path,
        port_forwards: ports,
        ssh_port,
    };

    let mut handle = driver.provision(&spec).await?;
    handle.image = service.image.clone().unwrap_or_default();
    handle.container_name = service.container_name_or(name);
    handle.ports = service.ports.clone().unwrap_or_default();
    handle.restart = service.restart.clone();
    handle.has_healthcheck = service.healthcheck.is_some();

    // Apple Silicon runs x86_64 VMs under emulation — boot is much slower
    let ssh_timeout = if config::is_apple_silicon() { 900 } else { 120 };
    driver.wait_for_ssh(&handle, ssh_timeout).await?;

    if handle.has_healthcheck {
        wait_for_healthcheck(driver, &handle, service).await?;
    }

    handle.save()?;
    Ok(handle)
}

async fn wait_for_healthcheck(
    driver: &LocalDriver, handle: &VmHandle,
    service: &compose::types::Service,
) -> Result<()> {
    let hc = service.healthcheck.as_ref().unwrap();
    let interval_secs = parse_duration_secs(hc.interval.as_deref()).unwrap_or(30);
    let retries = hc.retries.unwrap_or(3);
    let start_period = parse_duration_secs(hc.start_period.as_deref()).unwrap_or(0);
    let timeout_secs = start_period + (interval_secs * retries as u64) + 10;

    // On Apple Silicon, cloud-init installs Docker + pulls images under emulation
    // which takes much longer. Add extra grace time.
    let min_timeout = if config::is_apple_silicon() { 600 } else { 120 };
    let deadline = tokio::time::Instant::now()
        + std::time::Duration::from_secs(timeout_secs.max(min_timeout));

    // Wait for cloud-init to finish installing Docker before polling.
    // On Apple Silicon this takes ~5 minutes under emulation.
    let grace = if config::is_apple_silicon() {
        start_period.max(300)
    } else {
        start_period
    };
    if grace > 0 {
        info!(name = %handle.name, grace_secs = grace, "waiting for cloud-init before healthcheck");
        tokio::time::sleep(std::time::Duration::from_secs(grace)).await;
    }

    // Build the healthcheck command from the test field.
    // Format: ["CMD", "curl", "-f", "http://localhost"] or ["CMD-SHELL", "curl ..."]
    let check_cmd = if hc.test.first().map(|s| s.as_str()) == Some("CMD") {
        // CMD: run arguments directly
        hc.test[1..].join(" ")
    } else if hc.test.first().map(|s| s.as_str()) == Some("CMD-SHELL") {
        // CMD-SHELL: run via sh -c
        format!("sh -c '{}'", hc.test[1..].join(" "))
    } else {
        hc.test.join(" ")
    };

    loop {
        if tokio::time::Instant::now() > deadline {
            info!(name = %handle.name, "healthcheck timed out — marking as unhealthy");
            return Ok(());
        }

        let full_cmd = format!(
            "podman exec {} {}",
            handle.container_name, check_cmd
        );
        match driver.run_cmd(handle, &full_cmd).await {
            Ok(_) => {
                info!(name = %handle.name, "healthcheck passed");
                return Ok(());
            }
            Err(_) => {
                // Check failed — might be container not running yet, or check failing
            }
        }

        tokio::time::sleep(std::time::Duration::from_secs(interval_secs)).await;
    }
}

fn parse_duration_secs(s: Option<&str>) -> Option<u64> {
    let s = s?;
    let s = s.trim();
    if let Some(num) = s.strip_suffix('s') {
        num.parse().ok()
    } else if let Some(num) = s.strip_suffix('m') {
        num.parse::<u64>().ok().map(|n| n * 60)
    } else {
        s.parse().ok()
    }
}

async fn cmd_down(compose_path: &Path, volumes: bool) -> Result<()> {
    let project = project_name_from_compose(compose_path)?;
    let down_start = Instant::now();
    let handles = load_handles(&project)?;
    let service_count = handles.len();

    teardown_project(&project).await?;

    if volumes {
        let project_dir = config::project_state_dir(&project)?;
        if project_dir.exists() {
            std::fs::remove_dir_all(&project_dir)
                .context("failed to remove project state directory")?;
            println!("{} Removed volumes and state for project '{project}'", style("✓").green());
        }
    }

    println!(
        "{} Stopped {} service(s) in {:.1}s",
        style("✓").green(), service_count, down_start.elapsed().as_secs_f64()
    );
    Ok(())
}

async fn teardown_project(project: &str) -> Result<()> {
    let project_dir = config::project_state_dir(project)?;
    if !project_dir.exists() {
        return Ok(());
    }

    let driver = LocalDriver::new();
    let registry_path = port_registry_path()?;
    let mut registry = PortRegistry::load(&registry_path)?;

    let entries = std::fs::read_dir(&project_dir)?;
    for entry in entries {
        let entry = entry?;
        if !entry.path().is_dir() {
            continue;
        }

        let handle_path = entry.path().join("handle.json");
        if handle_path.exists() {
            match VmHandle::load(&handle_path) {
                Ok(handle) => {
                    println!("{} Stopping {}...", style("→").cyan(), handle.name);
                    if let Err(e) = driver.destroy(&handle).await {
                        eprintln!("{} Failed to stop {}: {e}", style("✗").red(), handle.name);
                        error!(service = %handle.name, error = %e, "error during teardown");
                    }
                    registry.release(project, &handle.name);
                }
                Err(e) => {
                    error!(path = %handle_path.display(), error = %e, "cannot load handle");
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
    }

    registry.save(&registry_path)?;
    Ok(())
}

async fn cmd_ps(compose_path: &Path) -> Result<()> {
    let project = project_name_from_compose(compose_path)?;
    let handles = load_handles(&project)?;

    if handles.is_empty() {
        println!("No services are running for project '{project}'");
        return Ok(());
    }

    let driver = LocalDriver::new();
    let mut rows: Vec<(String, String, VmStatus, String, String, String)> = Vec::new();

    for handle in &handles {
        let status = driver.status(handle).await.unwrap_or(VmStatus::Exited);

        let (cpu, memory) = if status == VmStatus::Running || status == VmStatus::Unhealthy {
            let mem = driver.run_cmd(handle, "free -b | awk '/Mem:/{print $3}'")
                .await.unwrap_or_default();
            let mem_bytes: u64 = mem.trim().parse().unwrap_or(0);
            let mem_gb = mem_bytes as f64 / 1_073_741_824.0;
            let cpu_str = driver.run_cmd(handle, "top -bn1 | head -3 | tail -1 | awk '{print $2}'")
                .await.unwrap_or_else(|_| "0%".to_string());
            (cpu_str.trim().to_string(), format!("{:.1} GB", mem_gb))
        } else {
            ("-".to_string(), "-".to_string())
        };

        rows.push((handle.name.clone(), handle.image.clone(), status, cpu, memory, handle.ports.join(", ")));
    }

    println!(
        "{:<12} {:<20} {:<12} {:<6} {:<10} PORTS",
        style("NAME").bold(), style("IMAGE").bold(), style("STATUS").bold(),
        style("CPU").bold(), style("MEMORY").bold()
    );
    let mut running = 0;
    let mut unhealthy = 0;
    let mut provisioning = 0;
    for (name, img, status, cpu, mem, ports) in &rows {
        match status {
            VmStatus::Running => running += 1,
            VmStatus::Unhealthy => unhealthy += 1,
            VmStatus::Provisioning => provisioning += 1,
            _ => {}
        }
        let status_str = format!("{:<12}", status);
        let status_styled = match status {
            VmStatus::Running => style(status_str).green(),
            VmStatus::Unhealthy => style(status_str).red(),
            VmStatus::Provisioning => style(status_str).yellow(),
            VmStatus::Exited => style(status_str).red().dim(),
        };
        println!("{:<12} {:<20} {} {:<6} {:<10} {}", name, img, status_styled, cpu, mem, ports);
    }
    println!();
    if provisioning > 0 || unhealthy > 0 {
        println!(
            "{} services ({running} running, {provisioning} provisioning, {unhealthy} unhealthy)",
            rows.len()
        );
    } else {
        println!("{running} services running");
    }
    Ok(())
}

async fn cmd_logs(compose_path: &Path, service: Option<String>, follow: bool) -> Result<()> {
    let project = project_name_from_compose(compose_path)?;
    let handles = load_handles(&project)?;
    let driver = LocalDriver::new();

    let targets: Vec<&VmHandle> = match &service {
        Some(name) => {
            let h = handles.iter().find(|h| h.name == *name)
                .ok_or_else(|| anyhow::anyhow!(
                    "service '{name}' is not running. Run `bazzctl ps` to see active services."
                ))?;
            vec![h]
        }
        None => handles.iter().collect(),
    };

    for handle in targets {
        let follow_flag = if follow { " --follow" } else { "" };
        let cmd = format!("podman logs {}{follow_flag}", handle.container_name);

        if service.is_none() {
            match driver.run_cmd(handle, &cmd).await {
                Ok(output) => {
                    for line in output.lines() {
                        println!("{} | {}", handle.name, line);
                    }
                }
                Err(e) => error!(service = %handle.name, error = %e, "failed to fetch logs"),
            }
        } else {
            match driver.run_cmd(handle, &cmd).await {
                Ok(output) => print!("{output}"),
                Err(e) => anyhow::bail!("failed to fetch logs for '{}': {e}", handle.name),
            }
        }
    }
    Ok(())
}

async fn cmd_exec(compose_path: &Path, service_name: &str, vm_mode: bool, command: &[String]) -> Result<()> {
    let project = project_name_from_compose(compose_path)?;
    let handles = load_handles(&project)?;

    let handle = handles.iter().find(|h| h.name == service_name)
        .ok_or_else(|| anyhow::anyhow!(
            "service '{service_name}' is not running. Run `bazzctl ps` to see active services."
        ))?;

    let driver = LocalDriver::new();
    let cmd_str = command.join(" ");

    let full_cmd = if vm_mode {
        cmd_str
    } else {
        format!("podman exec {} {}", handle.container_name, cmd_str)
    };

    match driver.run_cmd(handle, &full_cmd).await {
        Ok(output) => { print!("{output}"); Ok(()) }
        Err(e) => anyhow::bail!("command failed: {e}"),
    }
}

async fn cmd_build() -> Result<()> {
    let build_start = Instant::now();
    LocalDriver::check_prerequisites()?;

    if image::is_cached()? {
        println!("{} Rebuilding Bazzite base image...", style("→").cyan());
    } else {
        println!("{} Building Bazzite base image...", style("→").cyan());
    }
    let path = image::ensure_base_image(true).await?;
    println!(
        "{} Base image ready at {} ({:.1}s)",
        style("✓").green(), path.display(), build_start.elapsed().as_secs_f64()
    );
    Ok(())
}

fn load_handles(project: &str) -> Result<Vec<VmHandle>> {
    let project_dir = config::project_state_dir(project)?;
    if !project_dir.exists() {
        return Ok(Vec::new());
    }
    let mut handles = Vec::new();
    for entry in std::fs::read_dir(&project_dir)? {
        let entry = entry?;
        if entry.path().is_dir() {
            let handle_path = entry.path().join("handle.json");
            if handle_path.exists() {
                if let Ok(h) = VmHandle::load(&handle_path) {
                    handles.push(h);
                }
            }
        }
    }
    Ok(handles)
}

fn print_status_table(handles: &[VmHandle]) {
    println!(
        "{:<12} {:<20} {:<12} PORTS",
        style("NAME").bold(), style("IMAGE").bold(), style("STATUS").bold()
    );
    for h in handles {
        let ports = h.ports.join(", ");
        let status = format!("{:<12}", "running");
        println!("{:<12} {:<20} {} {}", h.name, h.image, style(status).green(), ports);
    }
}

async fn cmd_purge(force: bool) -> Result<()> {
    let started = Instant::now();
    let data_dir = config::data_dir()?;

    if !data_dir.exists() {
        println!("{} Nothing to purge.", style("✓").green());
        return Ok(());
    }

    if !force {
        println!(
            "{} This will permanently delete ALL bazzctl data:",
            style("!").yellow().bold()
        );
        println!("  - All project VMs and state");
        println!("  - Orphaned QEMU processes");
        println!("  - bazzctl podman machine (if exists)");
        println!("  - Base images, SSH keys, port registry");
        println!("  {}", data_dir.display());
        println!();
        print!("Continue? [y/N] ");
        std::io::stdout().flush()?;

        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if !answer.trim().eq_ignore_ascii_case("y") {
            println!("Aborted.");
            return Ok(());
        }
    }

    // Discover and teardown projects
    let mut projects_torn_down: usize = 0;
    if let Ok(entries) = std::fs::read_dir(&data_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let is_project = std::fs::read_dir(&path)
                .ok()
                .map(|sub_entries| {
                    sub_entries
                        .flatten()
                        .any(|e| e.path().is_dir() && e.path().join("handle.json").exists())
                })
                .unwrap_or(false);

            if is_project {
                let dir_name = entry.file_name();
                let project = dir_name.to_string_lossy();
                println!("{} Tearing down project '{project}'...", style("→").cyan());
                match teardown_project(&project).await {
                    Ok(()) => {
                        println!("  {} project '{project}' torn down", style("✓").green());
                        projects_torn_down += 1;
                    }
                    Err(e) => {
                        eprintln!("  {} project '{project}': {e}", style("✗").red());
                    }
                }
            }
        }
    }

    // Kill orphaned QEMU processes that reference our data directory
    vm::local::LocalDriver::kill_orphaned_qemu(&data_dir);

    // Best-effort: stop and remove bazzctl podman machine
    if which::which("podman").is_ok() {
        println!("{} Cleaning up bazzctl podman machine...", style("→").cyan());
        let _ = std::process::Command::new("podman")
            .args(["machine", "stop", "bazzctl"])
            .output();
        let _ = std::process::Command::new("podman")
            .args(["machine", "rm", "-f", "bazzctl"])
            .output();
    }

    std::fs::remove_dir_all(&data_dir).context("failed to remove data directory")?;

    println!(
        "\n{} Purge complete in {:.1}s: {} project(s) torn down, data directory removed: {}",
        style("✓").green().bold(),
        started.elapsed().as_secs_f64(),
        projects_torn_down,
        data_dir.display()
    );

    Ok(())
}
