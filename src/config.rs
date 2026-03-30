use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub fn data_dir() -> Result<PathBuf> {
    let base = dirs::data_local_dir()
        .ok_or_else(|| anyhow::anyhow!("cannot determine local data directory"))?;
    Ok(base.join("bazzctl"))
}

pub fn is_macos() -> bool {
    std::env::consts::OS == "macos"
}

pub fn is_apple_silicon() -> bool {
    std::env::consts::OS == "macos" && std::env::consts::ARCH == "aarch64"
}

pub fn is_pid_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_data_dir_is_platform_appropriate() {
        let dir = data_dir().unwrap();
        let dir_str = dir.to_string_lossy();
        if cfg!(target_os = "macos") {
            assert!(
                dir_str.contains("Application Support/bazzctl"),
                "macOS data dir should be in Application Support, got: {dir_str}"
            );
        } else {
            assert!(
                dir_str.contains(".local/share/bazzctl"),
                "Linux data dir should be in .local/share, got: {dir_str}"
            );
        }
    }

    #[test]
    fn test_all_paths_use_data_dir() {
        // Verify all path functions build on top of data_dir()
        let base = data_dir().unwrap();
        assert!(images_dir().unwrap().starts_with(&base));
        assert!(base_image_path().unwrap().starts_with(&base));
        assert!(port_registry_path().unwrap().starts_with(&base));
        assert!(ssh_key_path().unwrap().starts_with(&base));
        assert!(ssh_pubkey_path().unwrap().starts_with(&base));
    }
}

pub fn images_dir() -> Result<PathBuf> {
    Ok(data_dir()?.join("images"))
}

pub fn base_image_path() -> Result<PathBuf> {
    Ok(images_dir()?.join("bazzite-docker.qcow2"))
}

pub fn project_state_dir(project_name: &str) -> Result<PathBuf> {
    Ok(data_dir()?.join(project_name))
}

pub fn service_state_dir(project_name: &str, service_name: &str) -> Result<PathBuf> {
    Ok(project_state_dir(project_name)?.join(service_name))
}

pub fn port_registry_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("port-registry.json"))
}

pub fn ssh_key_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("id_ed25519"))
}

pub fn ssh_pubkey_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("id_ed25519.pub"))
}

pub fn project_name_from_compose(compose_path: &Path) -> Result<String> {
    let canonical = compose_path
        .canonicalize()
        .with_context(|| format!("cannot resolve path: {}", compose_path.display()))?;
    let parent = canonical
        .parent()
        .ok_or_else(|| anyhow::anyhow!("compose file has no parent directory"))?;
    let name = parent
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("cannot derive project name from path"))?
        .to_string_lossy()
        .to_string();
    Ok(name)
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)
        .with_context(|| format!("cannot create directory: {}", path.display()))?;
    Ok(())
}

pub fn ensure_ssh_keys() -> Result<(PathBuf, PathBuf)> {
    let priv_path = ssh_key_path()?;
    let pub_path = ssh_pubkey_path()?;

    if priv_path.exists() && pub_path.exists() {
        return Ok((priv_path, pub_path));
    }

    ensure_dir(&data_dir()?)?;

    // Generate Ed25519 key pair via ssh-keygen
    let status = std::process::Command::new("ssh-keygen")
        .args([
            "-t",
            "ed25519",
            "-f",
            &priv_path.to_string_lossy(),
            "-N",
            "",
            "-q",
        ])
        .status()
        .context("failed to run ssh-keygen")?;

    if !status.success() {
        anyhow::bail!("ssh-keygen failed with exit code {}", status);
    }

    // Set 0600 permissions on private key
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&priv_path, fs::Permissions::from_mode(0o600))
            .context("failed to set SSH key permissions")?;
    }

    Ok((priv_path, pub_path))
}
