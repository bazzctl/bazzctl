use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::compose::types::ParsedPort;

#[derive(Debug, Clone)]
pub struct VmSpec {
    pub id: Uuid,
    pub name: String,
    pub vcpus: u32,
    pub memory_mb: u32,
    pub disk_gb: u32,
    pub base_image: PathBuf,
    pub cloudinit_iso: PathBuf,
    pub port_forwards: Vec<ParsedPort>,
    pub ssh_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VmHandle {
    pub id: String,
    pub name: String,
    pub image: String,
    pub pid: Option<u32>,
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ip: Option<String>,
    pub state_path: PathBuf,
    pub container_name: String,
    pub ports: Vec<String>,
    pub restart: Option<String>,
    pub has_healthcheck: bool,
}

impl VmHandle {
    pub fn handle_path(&self) -> PathBuf {
        self.state_path.join("handle.json")
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(self.handle_path(), json)?;
        Ok(())
    }

    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        let json = std::fs::read_to_string(path)?;
        let handle: VmHandle = serde_json::from_str(&json)?;
        Ok(handle)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum VmStatus {
    Provisioning,
    Running,
    Unhealthy,
    Exited,
}

impl std::fmt::Display for VmStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmStatus::Provisioning => write!(f, "provisioning"),
            VmStatus::Running => write!(f, "running"),
            VmStatus::Unhealthy => write!(f, "unhealthy"),
            VmStatus::Exited => write!(f, "exited"),
        }
    }
}
