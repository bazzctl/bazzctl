# Architecture Overview

## Module Layout

```
src/
├── main.rs              Entry point and command orchestration
├── cli.rs               clap CLI definitions (all subcommands)
├── config.rs            Platform-aware paths and SSH key management
├── compose/
│   ├── types.rs         ComposeFile, Service, ParsedPort, ParsedVolume
│   └── parser.rs        YAML loading, validation, topological sort
├── vm/
│   ├── driver.rs        Driver async trait
│   ├── local.rs         QEMU LocalDriver implementation
│   ├── spec.rs          VmSpec, VmHandle, VmStatus
│   └── cloudinit.rs     Cloud-init ISO generation
├── network/
│   └── mod.rs           Global port registry
└── image/
    └── mod.rs           Base image download and cache
```

## Data Flow

```
docker-compose.yml
        │
        ▼
  ┌─────────────┐
  │ Compose      │  parse YAML, validate, extract services
  │ Parser       │
  └──────┬──────┘
         │
         ▼
  ┌─────────────┐
  │ Topological  │  resolve depends_on into boot waves
  │ Sort         │
  └──────┬──────┘
         │
         ▼
  ┌─────────────┐
  │ Orchestrator │  for each wave: provision VMs (sequential or concurrent)
  │ (main.rs)    │
  └──────┬──────┘
         │
    ┌────┴────┐
    ▼         ▼
┌────────┐ ┌────────┐
│ Cloud  │ │ Port   │  generate ISO, allocate SSH port
│ Init   │ │ Reg.   │
└───┬────┘ └───┬────┘
    │          │
    ▼          ▼
  ┌─────────────┐
  │ QEMU Driver │  launch VM, wait for SSH, run docker, healthcheck
  │ (local.rs)  │
  └─────────────┘
```

## Key Design Decisions

**One driver, not many.** The `Driver` trait exists to separate VM
lifecycle from orchestration logic. There is only one implementation
(`LocalDriver`) which uses QEMU on both Linux and macOS. Platform
differences are handled with `#[cfg]` conditionals inside the driver,
not with separate driver implementations.

**Bazzite everywhere.** The base VM image is a pre-built Bazzite x86_64
qcow2, downloaded from GitHub Releases. On
Apple Silicon this means full QEMU emulation. This is a deliberate
project choice — Bazzite is the point.

**No config file.** All configuration comes from the compose file
and CLI flags. There is no `~/.bazzctl.toml` or similar. This follows
the Simplicity & YAGNI constitution principle.

**Daemonized QEMU.** VMs are launched with `-daemonize` so bazzctl
exits after provisioning. State is tracked via PID files and JSON
handles in the state directory. The `down` command reads these to
find and kill VMs.
