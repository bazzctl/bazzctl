<p align="center">
  <img src="logo.png" alt="bazzctl logo" width="400">
</p>

<p align="center">
  <img src="https://img.shields.io/github/license/bazzctl/bazzctl?style=flat-square" alt="License">
  <img src="https://img.shields.io/badge/rust-2021_edition-b7410e?style=flat-square&logo=rust&logoColor=white" alt="Rust 2021">
  <img src="https://img.shields.io/badge/platform-linux_%7C_macOS-blue?style=flat-square" alt="Platform">
  <img src="https://img.shields.io/badge/isolation-full_VM-brightgreen?style=flat-square" alt="Full VM Isolation">
  <img src="https://img.shields.io/badge/enterprise-ready-purple?style=flat-square" alt="Enterprise Ready">
  <img src="https://img.shields.io/badge/cloud_native-compliant-informational?style=flat-square" alt="Cloud Native">
</p>

# bazzctl

> Blazingly fast container orchestration. One Bazzite virtual machine per service.

bazzctl is a drop-in replacement for Docker Compose that runs each service
in its own isolated [Bazzite](https://bazzite.gg) virtual machine. It reads
your existing `docker-compose.yml`, provisions one Bazzite VM per service, and
manages the full lifecycle — just like Compose, but with full VM isolation.

If you know `docker compose up`, you already know `bazzctl up`.

## Features

- Drop-in Docker Compose compatibility (`up`, `down`, `ps`, `logs`, `exec`)
- One VM per service with full Bazzite OS isolation
- Dependency-aware boot ordering via `depends_on`
- Concurrent provisioning for independent services
- Healthcheck-aware readiness detection
- Cross-platform: Linux (KVM) and macOS (HVF / emulation)
- Global port registry for running multiple projects simultaneously
- Colored, progress-aware CLI output
- Written in Rust

## Quick Start

```
bazzctl --file examples/docker-compose.yml up
```

The example stack runs Grafana, Nginx, a Python API, PostgreSQL, and Redis —
each in its own Bazzite VM. Once running, open [http://localhost:3000](http://localhost:3000)
for Grafana or [http://localhost:8080](http://localhost:8080) for Nginx.

## Installation

### Prerequisites

**Linux:**

```
sudo apt install qemu-system-x86 qemu-utils cloud-image-utils curl
```

**macOS:**

```
brew install qemu cdrtools curl
```

Requires macOS Ventura (13.0) or later.

### Install bazzctl

**From crates.io:**

```
cargo install bazzctl
```

**From source:**

```
git clone https://github.com/bazzctl/bazzctl.git
cd bazzctl
cargo install --path .
```

## Usage

```
bazzctl up                          # create and start all services
bazzctl down                        # stop all VMs
bazzctl down --volumes              # stop all VMs and remove state
bazzctl ps                          # display service status
bazzctl logs <service>              # fetch logs from a service
bazzctl logs --follow <service>     # stream logs in real-time
bazzctl exec <service> <cmd>        # run a command in the container
bazzctl exec --vm <service> <cmd>   # run a command on the VM host
bazzctl build                       # rebuild the Bazzite base image
bazzctl purge                       # remove ALL bazzctl data (VMs, images, keys)
bazzctl purge --force               # purge without confirmation
```

Specify an alternate compose file with `--file`:

```
bazzctl --file path/to/compose.yml up
```

## Compose Compatibility

bazzctl supports the following `docker-compose.yml` fields:

| Field | Status |
|-------|--------|
| `image` | Supported (required) |
| `ports` | Supported |
| `environment` / `env_file` | Supported (list and map formats) |
| `volumes` | Supported (bind mounts) |
| `depends_on` | Supported (boot ordering) |
| `command` | Supported (string and list formats) |
| `healthcheck` | Supported (readiness gating) |
| `container_name` / `restart` / `networks` | Supported |
| `build` / `deploy` / `secrets` / `configs` / `extends` | Silently ignored |

## Web Dashboard

The example stack includes a web dashboard that monitors all services.
Once running, open [http://localhost:9800](http://localhost:9800) to see
live service status with auto-refresh.

To add the dashboard to your own compose file, add a service with the
`BAZZCTL_SERVICES` environment variable listing your services:

```yaml
dashboard:
  image: node:22-alpine
  ports:
    - "9800:9800"
  environment:
    - BAZZCTL_SERVICES=db|postgres:15-alpine|5432,api|python:3.12-slim|5000
  volumes:
    - ./ui:/app
  command: "sh -c 'cd /app && npm install --production && node server.js'"
```

## Performance

Bazzite runs as an x86_64 VM on every platform. On Apple Silicon, QEMU
provides full x86_64 emulation via TCG. The first run downloads a pre-built
Bazzite image; subsequent runs reuse the cached image.

| Platform | QEMU Mode | Time (5-service stack) |
|----------|-----------|----------------------|
| Linux x86_64 | KVM (native) | ~5 min |
| macOS Intel | HVF (near-native) | ~10 min |
| macOS Apple Silicon | TCG (emulated) | ~30 min |

## Testing

```
cargo test
cargo clippy
```

If tools are missing, `bazzctl up` prints platform-specific install instructions.

**Full end-to-end test** (requires QEMU):

```
bazzctl --file examples/docker-compose.yml up
bazzctl ps
bazzctl logs api
bazzctl exec db psql -U bazzctl -d showcase -c "SELECT 1;"
bazzctl down
bazzctl purge --force
```

## Documentation

For architecture details and internals, see the [Wiki](wiki/).

## Contributing

1. Fork the repository
2. Create a feature branch
3. Ensure `cargo test` and `cargo clippy` pass
4. Submit a pull request

## License

MIT
