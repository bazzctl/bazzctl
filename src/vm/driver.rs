use anyhow::Result;
use async_trait::async_trait;

use super::spec::{VmHandle, VmSpec, VmStatus};

#[async_trait]
pub trait Driver: Send + Sync {
    /// Provision a new VM from a VmSpec. Returns a handle with connection info.
    async fn provision(&self, spec: &VmSpec) -> Result<VmHandle>;

    /// Destroy a VM by handle.
    async fn destroy(&self, handle: &VmHandle) -> Result<()>;

    /// Return current status of a VM.
    async fn status(&self, handle: &VmHandle) -> Result<VmStatus>;

    /// Run a shell command inside the VM via SSH. Returns stdout.
    async fn run_cmd(&self, handle: &VmHandle, cmd: &str) -> Result<String>;

    /// Block until the VM SSH port is reachable.
    async fn wait_for_ssh(&self, handle: &VmHandle, timeout_secs: u64) -> Result<()>;
}
