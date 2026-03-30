use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "bazzctl", about = "blazingly fast container orchestration")]
pub struct Cli {
    #[arg(short, long, default_value = "docker-compose.yml")]
    pub file: PathBuf,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Create and start all services
    Up {
        #[arg(long)]
        detach: bool,
    },
    /// Stop and remove all service VMs
    Down {
        #[arg(long)]
        volumes: bool,
    },
    /// Display status of service VMs
    Ps,
    /// Fetch logs from a service VM
    Logs {
        service: Option<String>,
        #[arg(short, long)]
        follow: bool,
    },
    /// Execute a command in a running service VM
    Exec {
        service: String,
        #[arg(long)]
        vm: bool,
        command: Vec<String>,
    },
    /// Build or rebuild the Bazzite base image
    Build,
    /// Remove ALL bazzctl data: VMs, images, SSH keys, port registry
    Purge {
        /// Skip confirmation prompt
        #[arg(long)]
        force: bool,
    },
}
