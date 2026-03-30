pub mod cloudinit;
pub mod driver;
pub mod local;
pub mod spec;

#[derive(thiserror::Error, Debug)]
pub enum VmError {
    #[error("VM '{name}' failed to become reachable within {timeout}s")]
    SshTimeout { name: String, timeout: u64 },

    #[error("missing required tools:\n{}", missing.iter().map(|(b, h)| format!("  - {b}: {h}")).collect::<Vec<_>>().join("\n"))]
    MissingBinary { missing: Vec<(String, String)> },

    #[error("VM '{name}' process exited unexpectedly")]
    ProcessExited { name: String },

    #[error("provisioning failed for service '{name}': {reason}")]
    ProvisionFailed { name: String, reason: String },
}
