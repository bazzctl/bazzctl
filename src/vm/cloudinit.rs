use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tera::Tera;

use crate::compose::types::{ParsedPort, ParsedVolume, Service};

pub struct ExtraFile {
    pub path: String,
    pub permissions: String,
    pub content: Vec<u8>,
}

pub struct CloudInitData {
    pub id: String,
    pub name: String,
    pub ssh_pubkey: String,
    pub image: String,
    pub container_name: String,
    pub restart: String,
    pub environment: Vec<(String, String)>,
    pub ports: Vec<ParsedPort>,
    pub volumes: Vec<ParsedVolume>,
    pub command: Option<String>,
    pub extra_files: Vec<ExtraFile>,
}

impl CloudInitData {
    pub fn from_service(
        id: &str,
        service_key: &str,
        service: &Service,
        ssh_pubkey: &str,
    ) -> Result<Self> {
        let image = service
            .image
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("service '{service_key}' has no image"))?
            .clone();

        let environment = service
            .environment
            .as_ref()
            .map(|e| e.to_pairs())
            .unwrap_or_default();

        let ports = ParsedPort::parse_all(&service.ports)?;
        let volumes = ParsedVolume::parse_all(&service.volumes)?;

        let command = service.command.as_ref().map(|c| c.to_string_arg());

        Ok(CloudInitData {
            id: id.to_string(),
            name: service_key.to_string(),
            ssh_pubkey: ssh_pubkey.to_string(),
            image,
            container_name: service.container_name_or(service_key),
            restart: service.restart.clone().unwrap_or_else(|| "no".to_string()),
            environment,
            ports,
            volumes,
            command,
            extra_files: Vec::new(),
        })
    }
}

/// Render cloud-init templates and produce an ISO.
pub fn render_cloudinit(
    data: &CloudInitData,
    template_dir: &Path,
    output_dir: &Path,
) -> Result<PathBuf> {
    let tera = Tera::new(&format!("{}/*.tera", template_dir.display()))
        .context("failed to load cloud-init templates")?;

    let mut ctx = tera::Context::new();
    ctx.insert("id", &data.id);
    ctx.insert("name", &data.name);
    ctx.insert("ssh_pubkey", &data.ssh_pubkey);
    ctx.insert("image", &data.image);
    ctx.insert("container_name", &data.container_name);
    ctx.insert("restart", &data.restart);
    ctx.insert("command", &data.command);

    // Build the run.sh script and base64-encode it to avoid YAML escaping issues
    // with commands that contain quotes, newlines, or special characters
    let run_script = build_run_script(data);
    let run_script_b64 = simple_base64_encode(run_script.as_bytes());
    ctx.insert("run_script_b64", &run_script_b64);

    // Environment as key=value pairs for template iteration
    let env_pairs: Vec<std::collections::HashMap<&str, &str>> = data
        .environment
        .iter()
        .map(|(k, v)| {
            let mut m = std::collections::HashMap::new();
            m.insert("key", k.as_str());
            m.insert("value", v.as_str());
            m
        })
        .collect();
    ctx.insert("environment", &env_pairs);

    // Ports for template
    let port_data: Vec<std::collections::HashMap<&str, u16>> = data
        .ports
        .iter()
        .map(|p| {
            let mut m = std::collections::HashMap::new();
            m.insert("container_port", p.container_port);
            m.insert("host_port", p.host_port);
            m
        })
        .collect();
    ctx.insert("ports", &port_data);

    // Volumes for template
    let vol_data: Vec<std::collections::HashMap<String, String>> = data
        .volumes
        .iter()
        .map(|v| {
            let mut m = std::collections::HashMap::new();
            m.insert("host_path".to_string(), v.host_path.display().to_string());
            m.insert("container_path".to_string(), v.container_path.clone());
            m.insert(
                "read_only".to_string(),
                if v.read_only {
                    "true".to_string()
                } else {
                    "false".to_string()
                },
            );
            m
        })
        .collect();
    ctx.insert("volumes", &vol_data);

    // Extra files to write via cloud-init
    let extra_files_data: Vec<std::collections::HashMap<String, String>> = data
        .extra_files
        .iter()
        .map(|f| {
            let mut m = std::collections::HashMap::new();
            m.insert("path".to_string(), f.path.clone());
            m.insert("permissions".to_string(), f.permissions.clone());
            m.insert("content_b64".to_string(), simple_base64_encode(&f.content));
            m
        })
        .collect();
    ctx.insert("extra_files", &extra_files_data);

    let user_data = tera
        .render("user-data.tera", &ctx)
        .context("failed to render user-data template")?;
    let meta_data = tera
        .render("meta-data.tera", &ctx)
        .context("failed to render meta-data template")?;

    // Write temp files and generate cloud-init ISO
    let user_data_path = output_dir.join("user-data");
    let meta_data_path = output_dir.join("meta-data");
    let iso_path = output_dir.join("cloudinit.iso");

    std::fs::write(&user_data_path, user_data).context("failed to write user-data")?;
    std::fs::write(&meta_data_path, meta_data).context("failed to write meta-data")?;

    generate_cloudinit_iso(&iso_path, &user_data_path, &meta_data_path)?;

    Ok(iso_path)
}

/// Generate a cloud-init seed ISO using the platform-appropriate tool.
/// - Linux: cloud-localds
/// - macOS: mkisofs (from cdrtools)
pub fn generate_cloudinit_iso(
    iso_path: &Path,
    user_data_path: &Path,
    meta_data_path: &Path,
) -> Result<()> {
    let status = if crate::config::is_macos() {
        // macOS: use mkisofs from cdrtools (brew install cdrtools)
        std::process::Command::new("mkisofs")
            .args([
                "-output",
                &iso_path.to_string_lossy(),
                "-volid",
                "cidata",
                "-joliet",
                "-rock",
            ])
            .arg(user_data_path)
            .arg(meta_data_path)
            .status()
            .context("failed to run mkisofs. Install it: brew install cdrtools")?
    } else {
        // Linux: use cloud-localds
        std::process::Command::new("cloud-localds")
            .arg(iso_path)
            .arg(user_data_path)
            .arg(meta_data_path)
            .status()
            .context("failed to run cloud-localds")?
    };

    if !status.success() {
        let tool = if crate::config::is_macos() {
            "mkisofs"
        } else {
            "cloud-localds"
        };
        anyhow::bail!("{tool} failed with exit code {status}");
    }

    Ok(())
}

/// Build the podman run shell script for a service.
fn build_run_script(data: &CloudInitData) -> String {
    let mut script = String::from("#!/bin/bash\nset -e\n");

    // Ensure volume source directories exist on the VM.
    for vol in &data.volumes {
        let src = vol.host_path.to_string_lossy();
        // Create parent directory for file mounts, or the directory itself for dir mounts
        if src.contains('.') {
            // Likely a file path — create parent directory
            if let Some(parent) = vol.host_path.parent() {
                script.push_str(&format!("mkdir -p \"{}\"\n", parent.display()));
            }
        } else {
            script.push_str(&format!("mkdir -p \"{}\"\n", src));
        }
    }

    script.push_str("podman run -d \\\n");
    script.push_str(&format!("  --name {} \\\n", data.container_name));
    script.push_str(&format!("  --restart {} \\\n", data.restart));
    script.push_str("  --env-file /etc/bazzctl/service.env \\\n");
    for port in &data.ports {
        script.push_str(&format!(
            "  -p {}:{} \\\n",
            port.container_port, port.container_port
        ));
    }
    for vol in &data.volumes {
        script.push_str(&format!(
            "  -v {}:{}{} \\\n",
            vol.host_path.display(),
            vol.container_path,
            if vol.read_only { ":ro" } else { "" }
        ));
    }
    script.push_str(&format!("  {}", data.image));
    if let Some(cmd) = &data.command {
        script.push(' ');
        script.push_str(cmd);
    }
    script.push('\n');
    script
}

/// Minimal base64 encoder (no external dependency needed).
fn simple_base64_encode(input: &[u8]) -> String {
    const CHARS: &[u8] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(CHARS[((triple >> 18) & 0x3F) as usize] as char);
        result.push(CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            result.push(CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if chunk.len() > 2 {
            result.push(CHARS[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
    }
    result
}
