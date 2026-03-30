use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};

const PORT_START: u16 = 52200;
const PORT_END: u16 = 53200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortEntry {
    pub port: u16,
    pub pid: u32,
    pub project: String,
    pub service: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PortRegistry {
    pub entries: HashMap<String, PortEntry>,
}

impl PortRegistry {
    fn registry_key(project: &str, service: &str) -> String {
        format!("{project}:{service}")
    }

    /// Load the registry from disk with file locking.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(PortRegistry::default());
        }

        let file = fs::File::open(path).context("cannot open port registry")?;
        file.lock_shared().context("cannot lock port registry")?;
        let registry: PortRegistry =
            serde_json::from_reader(&file).unwrap_or_else(|_| PortRegistry::default());
        file.unlock().ok();
        Ok(registry)
    }

    /// Save the registry to disk with exclusive file locking.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            crate::config::ensure_dir(parent)?;
        }
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .context("cannot open port registry for writing")?;
        file.lock_exclusive()
            .context("cannot lock port registry")?;
        serde_json::to_writer_pretty(&file, self)?;
        file.unlock().ok();
        Ok(())
    }

    /// Remove entries whose PID is no longer running.
    pub fn cleanup_stale(&mut self) {
        self.entries.retain(|_, entry| is_pid_alive(entry.pid));
    }

    /// Allocate a free SSH port for a project/service pair.
    pub fn allocate(
        &mut self,
        project: &str,
        service: &str,
        pid: u32,
    ) -> Result<u16> {
        self.cleanup_stale();

        let key = Self::registry_key(project, service);

        // If already allocated, still alive, and port is genuinely free, reuse
        if let Some(entry) = self.entries.get(&key) {
            if is_pid_alive(entry.pid) && is_port_free(entry.port) {
                return Ok(entry.port);
            }
            // Port is occupied at the OS level — drop stale entry so we reallocate
            if !is_port_free(entry.port) {
                let stale_key = key.clone();
                self.entries.remove(&stale_key);
            }
        }

        let used_ports: std::collections::HashSet<u16> =
            self.entries.values().map(|e| e.port).collect();

        for port in PORT_START..PORT_END {
            if !used_ports.contains(&port) && is_port_free(port) {
                self.entries.insert(
                    key,
                    PortEntry {
                        port,
                        pid,
                        project: project.to_string(),
                        service: service.to_string(),
                    },
                );
                return Ok(port);
            }
        }

        anyhow::bail!(
            "no free SSH ports available in range {PORT_START}-{PORT_END}. \
             Run `bazzctl down` on unused projects to free ports."
        );
    }

    /// Release a port allocation.
    pub fn release(&mut self, project: &str, service: &str) {
        let key = Self::registry_key(project, service);
        self.entries.remove(&key);
    }
}

fn is_pid_alive(pid: u32) -> bool {
    crate::config::is_pid_alive(pid)
}

/// Check whether a port is actually free at the OS level by attempting a TCP bind.
fn is_port_free(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own_pid() -> u32 {
        std::process::id()
    }

    #[test]
    fn test_allocate_returns_port_in_range() {
        let mut reg = PortRegistry::default();
        let port = reg.allocate("test", "web", own_pid()).unwrap();
        assert!(port >= PORT_START && port < PORT_END);
    }

    #[test]
    fn test_allocate_different_services_get_different_ports() {
        let mut reg = PortRegistry::default();
        let p1 = reg.allocate("test", "web", own_pid()).unwrap();
        let p2 = reg.allocate("test", "db", own_pid()).unwrap();
        assert_ne!(p1, p2);
    }

    #[test]
    fn test_release_frees_port() {
        let mut reg = PortRegistry::default();
        let _p = reg.allocate("test", "web", own_pid()).unwrap();
        reg.release("test", "web");
        assert!(!reg.entries.contains_key("test:web"));
    }

    #[test]
    fn test_cleanup_stale_removes_dead_pids() {
        let mut reg = PortRegistry::default();
        reg.entries.insert(
            "test:dead".to_string(),
            PortEntry {
                port: 52200,
                pid: 4294967, // unlikely to be alive
                project: "test".to_string(),
                service: "dead".to_string(),
            },
        );
        reg.cleanup_stale();
        assert!(reg.entries.is_empty());
    }

    #[test]
    fn test_concurrent_projects_get_different_ports() {
        let mut reg = PortRegistry::default();
        let p1 = reg.allocate("project-a", "web", own_pid()).unwrap();
        let p2 = reg.allocate("project-b", "web", own_pid()).unwrap();
        assert_ne!(p1, p2);
    }

    #[test]
    fn test_allocate_skips_os_occupied_port() {
        // Bind a port in the range so the allocator must skip it
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
            .expect("failed to bind test port");
        let occupied = listener.local_addr().unwrap().port();

        // Only test if the OS gave us a port inside our allocation range
        if occupied >= PORT_START && occupied < PORT_END {
            let mut reg = PortRegistry::default();
            let port = reg.allocate("skip-test", "web", own_pid()).unwrap();
            assert_ne!(port, occupied, "should skip port that is occupied at OS level");
        }

        drop(listener);
    }

    #[test]
    fn test_reuse_reallocates_when_port_occupied() {
        // Bind a port to simulate an occupied port
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
            .expect("failed to bind test port");
        let occupied = listener.local_addr().unwrap().port();

        let mut reg = PortRegistry::default();
        // Insert a stale entry pointing at the occupied port
        reg.entries.insert(
            "reuse-test:web".to_string(),
            PortEntry {
                port: occupied,
                pid: own_pid(),
                project: "reuse-test".to_string(),
                service: "web".to_string(),
            },
        );

        // Should NOT reuse the occupied port; should allocate a new one
        let port = reg.allocate("reuse-test", "web", own_pid()).unwrap();
        assert_ne!(port, occupied);

        drop(listener);
    }
}
