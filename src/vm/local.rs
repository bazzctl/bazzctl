use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use tracing::{debug, info};

use super::driver::Driver;
use super::spec::{VmHandle, VmSpec, VmStatus};
use super::VmError;

#[derive(Default)]
pub struct LocalDriver;

impl LocalDriver {
    pub fn new() -> Self {
        LocalDriver
    }

    /// Check that all required host binaries are present.
    /// Returns platform-specific install hints.
    pub fn check_prerequisites() -> Result<()> {
        let required = platform_prerequisites();

        let mut missing = Vec::new();
        for (bin, hint) in &required {
            if which::which(bin).is_err() {
                missing.push((bin.to_string(), hint.to_string()));
            }
        }

        if !missing.is_empty() {
            return Err(VmError::MissingBinary { missing }.into());
        }

        Ok(())
    }

    /// Returns the QEMU acceleration flags for the current platform.
    fn accel_args() -> Vec<String> {
        if crate::config::is_apple_silicon() {
            // Apple Silicon: x86_64 emulation via TCG (no accel flag)
            vec![]
        } else if crate::config::is_macos() {
            vec!["-accel".to_string(), "hvf".to_string()]
        } else {
            vec!["-accel".to_string(), "kvm".to_string()]
        }
    }

    /// Build the QEMU command line for launching a VM.
    fn build_qemu_cmd(spec: &VmSpec) -> Vec<String> {
        let state_dir = spec.cloudinit_iso.parent().unwrap();
        let overlay = state_dir.join(format!("overlay-{}.qcow2", spec.name));

        let mut args = Self::accel_args();
        args.extend_from_slice(&[
            "-name".to_string(),
            spec.name.clone(),
            "-m".to_string(),
            spec.memory_mb.to_string(),
            "-smp".to_string(),
            spec.vcpus.to_string(),
            "-drive".to_string(),
            format!(
                "file={},format=qcow2,if=virtio,cache=writeback",
                overlay.display()
            ),
            "-cdrom".to_string(),
            spec.cloudinit_iso.display().to_string(),
        ]);

        // Build netdev with port forwards
        let mut netdev = format!("user,id=net0,hostfwd=tcp::{}-:22", spec.ssh_port);
        for pf in &spec.port_forwards {
            netdev.push_str(&format!(
                ",hostfwd={}::{}-:{}",
                pf.protocol, pf.host_port, pf.container_port
            ));
        }
        args.extend_from_slice(&["-netdev".to_string(), netdev]);
        args.extend_from_slice(&[
            "-device".to_string(),
            "virtio-net-pci,netdev=net0".to_string(),
        ]);

        let serial_log = state_dir.join(format!("{}.log", spec.name));
        args.extend_from_slice(&[
            "-display".to_string(),
            "none".to_string(),
            "-serial".to_string(),
            format!("file:{}", serial_log.display()),
            "-daemonize".to_string(),
            "-pidfile".to_string(),
            state_dir
                .join(format!("{}.pid", spec.name))
                .display()
                .to_string(),
        ]);

        args
    }

    /// Create an overlay qcow2 backed by the base image.
    /// Removes any stale overlay file first to avoid lock conflicts.
    fn create_overlay(base: &Path, output: &Path, _size_gb: u32) -> Result<()> {
        // Remove stale overlay if it exists (may be locked by a dead QEMU)
        if output.exists() {
            let _ = std::fs::remove_file(output);
        }

        // Don't specify a size — inherit from the base image.
        // Specifying a smaller size than the base would truncate the disk.
        let status = std::process::Command::new("qemu-img")
            .args([
                "create",
                "-f",
                "qcow2",
                "-b",
                &base.to_string_lossy(),
                "-F",
                "qcow2",
                &output.to_string_lossy(),
            ])
            .status()
            .context("failed to run qemu-img")?;

        if !status.success() {
            anyhow::bail!("qemu-img create failed");
        }
        Ok(())
    }

    /// Kill any QEMU processes that match a PID file in the given state directory.
    fn kill_stale_qemu(state_path: &Path, name: &str) {
        if let Some(pid) = Self::read_pid(state_path, name) {
            if Self::is_pid_alive(pid) {
                debug!(name, pid, "killing stale QEMU process");
                unsafe { libc::kill(pid as i32, libc::SIGKILL); }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }

    fn read_pid(state_path: &Path, name: &str) -> Option<u32> {
        let pid_file = state_path.join(format!("{name}.pid"));
        std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|s| s.trim().parse().ok())
    }

    fn is_pid_alive(pid: u32) -> bool {
        crate::config::is_pid_alive(pid)
    }

    /// Kill any orphaned QEMU processes whose command line references the given data directory.
    /// This is best-effort — errors from pgrep or kill are silently ignored.
    pub fn kill_orphaned_qemu(data_dir: &Path) {
        let output = match std::process::Command::new("pgrep")
            .args(["-af", "qemu-system-x86_64"])
            .output()
        {
            Ok(o) => o,
            Err(_) => return,
        };

        let stdout = String::from_utf8_lossy(&output.stdout);
        let data_dir_str = data_dir.to_string_lossy();

        for line in stdout.lines() {
            if !line.contains(data_dir_str.as_ref()) {
                continue;
            }
            let pid: i32 = match line.split_whitespace().next().and_then(|s| s.parse().ok()) {
                Some(p) => p,
                None => continue,
            };
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
            println!(
                "{} Killed orphaned QEMU process (PID {pid})",
                console::style("→").cyan()
            );
        }
    }
}

#[async_trait]
impl Driver for LocalDriver {
    async fn provision(&self, spec: &VmSpec) -> Result<VmHandle> {
        let state_dir = spec.cloudinit_iso.parent().unwrap();
        let overlay = state_dir.join(format!("overlay-{}.qcow2", spec.name));

        // Kill any stale QEMU from a previous run before creating overlay
        Self::kill_stale_qemu(state_dir, &spec.name);

        debug!(name = %spec.name, "creating overlay qcow2");
        Self::create_overlay(&spec.base_image, &overlay, spec.disk_gb)?;

        let qemu_args = Self::build_qemu_cmd(spec);
        debug!(name = %spec.name, args = ?qemu_args, "launching QEMU");

        let output = tokio::process::Command::new("qemu-system-x86_64")
            .args(&qemu_args)
            .output()
            .await
            .context("failed to launch QEMU")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            tracing::error!(name = %spec.name, stderr = %stderr, "QEMU failed to start");
            return Err(VmError::ProvisionFailed {
                name: spec.name.clone(),
                reason: format!("QEMU exited with code {}: {}", output.status, stderr.trim()),
            }
            .into());
        }

        let pid = Self::read_pid(state_dir, &spec.name);
        info!(name = %spec.name, pid = ?pid, "QEMU started");

        let handle = VmHandle {
            id: spec.id.to_string(),
            name: spec.name.clone(),
            image: String::new(),
            pid,
            ssh_host: "127.0.0.1".to_string(),
            ssh_port: spec.ssh_port,
            ip: None,
            state_path: state_dir.to_path_buf(),
            container_name: spec.name.clone(),
            ports: Vec::new(),
            restart: None,
            has_healthcheck: false,
        };

        Ok(handle)
    }

    async fn destroy(&self, handle: &VmHandle) -> Result<()> {
        // Best-effort: stop the container
        let stop_cmd = format!("podman stop {}", handle.container_name);
        let _ = self.run_cmd(handle, &stop_cmd).await;

        // Kill QEMU by PID
        if let Some(pid) = handle.pid {
            if Self::is_pid_alive(pid) {
                debug!(name = %handle.name, pid, "killing QEMU process");
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            } else {
                debug!(name = %handle.name, pid, "QEMU process already exited");
            }
        }

        // Clean up state files
        let state = &handle.state_path;
        let _ = std::fs::remove_file(state.join(format!("overlay-{}.qcow2", handle.name)));
        let _ = std::fs::remove_file(state.join("cloudinit.iso"));
        let _ = std::fs::remove_file(state.join(format!("{}.pid", handle.name)));
        let _ = std::fs::remove_file(handle.handle_path());
        let _ = std::fs::remove_file(state.join("user-data"));
        let _ = std::fs::remove_file(state.join("meta-data"));
        let _ = std::fs::remove_dir(state);

        info!(name = %handle.name, "VM destroyed");
        Ok(())
    }

    async fn status(&self, handle: &VmHandle) -> Result<VmStatus> {
        match handle.pid {
            Some(pid) if Self::is_pid_alive(pid) => {}
            _ => return Ok(VmStatus::Exited),
        }

        if handle.has_healthcheck {
            let inspect_cmd = format!(
                "podman inspect --format '{{{{.State.Health.Status}}}}' {}",
                handle.container_name
            );
            match self.run_cmd(handle, &inspect_cmd).await {
                Ok(output) => {
                    let s = output.trim();
                    if s == "healthy" {
                        Ok(VmStatus::Running)
                    } else if s == "unhealthy" {
                        Ok(VmStatus::Unhealthy)
                    } else {
                        Ok(VmStatus::Provisioning)
                    }
                }
                Err(_) => Ok(VmStatus::Provisioning),
            }
        } else {
            match self.run_cmd(handle, "echo ok").await {
                Ok(_) => Ok(VmStatus::Running),
                Err(_) => Ok(VmStatus::Provisioning),
            }
        }
    }

    async fn run_cmd(&self, handle: &VmHandle, cmd: &str) -> Result<String> {
        self.run_cmd_as(handle, cmd, "bazzite").await
    }

    async fn wait_for_ssh(&self, handle: &VmHandle, timeout_secs: u64) -> Result<()> {
        self.wait_for_ssh_user(handle, timeout_secs, "bazzite")
            .await
    }
}

impl LocalDriver {
    /// Run an SSH command as a specific user.
    pub async fn run_cmd_as(
        &self,
        handle: &VmHandle,
        cmd: &str,
        user: &str,
    ) -> Result<String> {
        use russh::*;
        use russh_keys::*;

        let key_path = crate::config::ssh_key_path()?;
        let key = load_secret_key(&key_path, None)
            .with_context(|| format!("cannot load SSH key: {}", key_path.display()))?;

        let config = std::sync::Arc::new(client::Config::default());
        let addr = format!("{}:{}", handle.ssh_host, handle.ssh_port);

        struct Handler;
        #[async_trait]
        impl client::Handler for Handler {
            type Error = anyhow::Error;

            async fn check_server_key(
                &mut self,
                _server_public_key: &russh_keys::key::PublicKey,
            ) -> std::result::Result<bool, Self::Error> {
                Ok(true)
            }
        }

        let mut session = client::connect(config, &addr, Handler)
            .await
            .with_context(|| format!("SSH connect to {} failed", addr))?;

        let auth = session
            .authenticate_publickey(user, std::sync::Arc::new(key))
            .await
            .context("SSH authentication failed")?;

        if !auth {
            anyhow::bail!("SSH authentication rejected");
        }

        let mut channel = session.channel_open_session().await?;
        channel.exec(true, cmd).await?;

        let mut output = Vec::new();
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } => {
                    output.extend_from_slice(&data);
                }
                ChannelMsg::ExtendedData { data, .. } => {
                    debug!(
                        name = %handle.name,
                        stderr = %String::from_utf8_lossy(&data),
                        "run_cmd stderr"
                    );
                }
                _ => {}
            }
        }

        Ok(String::from_utf8_lossy(&output).to_string())
    }

    /// Wait for SSH to become reachable with a specific user.
    pub async fn wait_for_ssh_user(
        &self,
        handle: &VmHandle,
        timeout_secs: u64,
        user: &str,
    ) -> Result<()> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);

        loop {
            if tokio::time::Instant::now() > deadline {
                return Err(VmError::SshTimeout {
                    name: handle.name.clone(),
                    timeout: timeout_secs,
                }
                .into());
            }

            if let Some(pid) = handle.pid {
                if !Self::is_pid_alive(pid) {
                    return Err(VmError::ProcessExited {
                        name: handle.name.clone(),
                    }
                    .into());
                }
            }

            match self.run_cmd_as(handle, "echo ready", user).await {
                Ok(output) if output.trim() == "ready" => {
                    info!(name = %handle.name, "SSH is reachable");
                    return Ok(());
                }
                _ => {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }
}

/// Returns the platform-specific list of required binaries and install hints.
fn platform_prerequisites() -> Vec<(&'static str, &'static str)> {
    if crate::config::is_macos() {
        vec![
            ("qemu-system-x86_64", "Install QEMU: brew install qemu"),
            ("qemu-img", "Install QEMU: brew install qemu"),
            ("mkisofs", "Install cdrtools: brew install cdrtools"),
            ("curl", "Install curl: brew install curl"),
        ]
    } else {
        vec![
            ("qemu-system-x86_64", "Install QEMU: sudo apt install qemu-system-x86"),
            ("qemu-img", "Install QEMU utilities: sudo apt install qemu-utils"),
            ("cloud-localds", "Install cloud-image-utils: sudo apt install cloud-image-utils"),
            ("ip", "Install iproute2: sudo apt install iproute2"),
            ("curl", "Install curl: sudo apt install curl"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::types::ParsedPort;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn test_spec() -> VmSpec {
        VmSpec {
            id: Uuid::new_v4(),
            name: "web".to_string(),
            vcpus: 2,
            memory_mb: 4096,
            disk_gb: 20,
            base_image: PathBuf::from("/tmp/base.qcow2"),
            cloudinit_iso: PathBuf::from("/tmp/web/cloudinit.iso"),
            port_forwards: vec![ParsedPort {
                host_port: 8080,
                container_port: 80,
                protocol: "tcp".to_string(),
            }],
            ssh_port: 52200,
        }
    }

    #[test]
    fn test_qemu_cmd_contains_name() {
        let spec = test_spec();
        let args = LocalDriver::build_qemu_cmd(&spec);
        let name_idx = args.iter().position(|a| a == "-name").unwrap();
        assert_eq!(args[name_idx + 1], "web");
    }

    #[test]
    fn test_qemu_cmd_contains_memory() {
        let spec = test_spec();
        let args = LocalDriver::build_qemu_cmd(&spec);
        let mem_idx = args.iter().position(|a| a == "-m").unwrap();
        assert_eq!(args[mem_idx + 1], "4096");
    }

    #[test]
    fn test_qemu_cmd_contains_port_forward() {
        let spec = test_spec();
        let args = LocalDriver::build_qemu_cmd(&spec);
        let netdev = args.iter().find(|a| a.starts_with("user,")).unwrap();
        assert!(netdev.contains("hostfwd=tcp::52200-:22"));
        assert!(netdev.contains("hostfwd=tcp::8080-:80"));
    }

    #[test]
    fn test_qemu_cmd_has_daemonize() {
        let spec = test_spec();
        let args = LocalDriver::build_qemu_cmd(&spec);
        assert!(args.contains(&"-daemonize".to_string()));
    }

    #[test]
    fn test_qemu_cmd_has_pidfile() {
        let spec = test_spec();
        let args = LocalDriver::build_qemu_cmd(&spec);
        assert!(args.contains(&"-pidfile".to_string()));
        let pid_idx = args.iter().position(|a| a == "-pidfile").unwrap();
        assert!(args[pid_idx + 1].contains("web.pid"));
    }

    #[test]
    fn test_qemu_cmd_has_platform_accel() {
        let spec = test_spec();
        let args = LocalDriver::build_qemu_cmd(&spec);
        if crate::config::is_apple_silicon() {
            assert!(
                !args.contains(&"-accel".to_string()),
                "Apple Silicon should not have -accel flag"
            );
        } else if crate::config::is_macos() {
            assert!(args.contains(&"hvf".to_string()));
        } else {
            assert!(args.contains(&"kvm".to_string()));
        }
    }

    #[test]
    fn test_prerequisites_are_platform_appropriate() {
        let prereqs = platform_prerequisites();
        let hints: Vec<&str> = prereqs.iter().map(|(_, h)| *h).collect();
        if crate::config::is_macos() {
            for hint in &hints {
                assert!(
                    hint.contains("brew"),
                    "macOS hint should reference brew, got: {hint}"
                );
                assert!(
                    !hint.contains("apt"),
                    "macOS hint should not reference apt, got: {hint}"
                );
            }
            let bins: Vec<&str> = prereqs.iter().map(|(b, _)| *b).collect();
            assert!(bins.contains(&"mkisofs"));
            assert!(!bins.contains(&"cloud-localds"));
        } else {
            for hint in &hints {
                assert!(
                    hint.contains("apt"),
                    "Linux hint should reference apt, got: {hint}"
                );
            }
            let bins: Vec<&str> = prereqs.iter().map(|(b, _)| *b).collect();
            assert!(bins.contains(&"cloud-localds"));
            assert!(!bins.contains(&"mkisofs"));
        }
    }
}
