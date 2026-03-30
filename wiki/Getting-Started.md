# Getting Started

This guide walks you through installing bazzctl, setting up prerequisites,
and running your first multi-service stack.

## 1. Install Prerequisites

bazzctl needs QEMU (to run VMs) and a cloud-init ISO tool (to configure
VMs on boot).

### Linux (Debian/Ubuntu)

```
sudo apt update
sudo apt install qemu-system-x86 qemu-utils cloud-image-utils iproute2
```

Verify KVM is available:

```
ls /dev/kvm
```

If `/dev/kvm` does not exist, enable hardware virtualization in your BIOS
settings (usually called "Intel VT-x" or "AMD-V").

### Linux (Fedora)

```
sudo dnf install qemu-kvm qemu-img cloud-utils
```

### macOS

Install via [Homebrew](https://brew.sh):

```
brew install qemu cdrtools
```

Requires macOS Ventura (13.0) or later.

### Verify Everything

Run these commands to confirm all tools are installed:

```
qemu-system-x86_64 --version
qemu-img --version
```

On Linux, also verify:

```
cloud-localds --help
ip link
```

On macOS, also verify:

```
mkisofs --version
```

## 2. Install bazzctl

### From crates.io

```
cargo install bazzctl
```

### From source

```
git clone https://github.com/bazzctl/bazzctl.git
cd bazzctl
cargo install --path .
```

### Verify the installation

```
bazzctl --help
```

You should see:

```
blazingly fast container orchestration

Usage: bazzctl [OPTIONS] <COMMAND>

Commands:
  up     Create and start all services
  down   Stop and remove all service VMs
  ps     Display status of service VMs
  logs   Fetch logs from a service VM
  exec   Execute a command in a running service VM
  build  Build or rebuild the Bazzite base image
  purge  Remove ALL bazzctl data: VMs, images, SSH keys, port registry
  help   Print this message or the help of the given subcommand(s)

Options:
  -f, --file <FILE>  [default: docker-compose.yml]
  -h, --help         Print help
```

## 3. Run the Showcase

bazzctl ships with a showcase compose file in `examples/` that
demonstrates all supported features.

### What's in the showcase

| Service | Image | Port | Role |
|---------|-------|------|------|
| **grafana** | grafana/grafana:latest | 3000 | Monitoring dashboard with PostgreSQL datasource |
| **web** | nginx:latest | 8080 | Reverse proxy |
| **api** | python:3.12-slim | 5000 | Python HTTP server |
| **db** | postgres:15-alpine | — | PostgreSQL database |
| **cache** | redis:7-alpine | 6379 | Redis cache |

The boot order is: `db` + `cache` (concurrent) → `api` + `grafana` (both depend on db) → `web` (depends on api).

### Launch it

```
bazzctl --file examples/docker-compose.yml up
```

On first run, bazzctl downloads the pre-built Bazzite base image from
GitHub. This takes several minutes (longer on slower connections — see
[Platform Support](Platform-Support.md) for details). The image is
cached and reused on subsequent runs.

You'll see progress spinners for each service:

```
⠋ Provisioning db...
⠋ Provisioning cache...
```

Once complete, a summary table appears:

```
NAME       IMAGE                   STATUS    PORTS
db         postgres:15-alpine      running
cache      redis:7-alpine          running   6379
api        python:3.12-slim        running   5000
grafana    grafana/grafana:latest  running   3000
web        nginx:latest            running   8080

5 services running
```

### Open the dashboard

```
open http://localhost:3000
```

Grafana opens with a pre-configured PostgreSQL datasource. You can
explore the default dashboard, which shows connectivity to the database
and cache services.

### Explore

Check service status:

```
bazzctl ps
```

View logs from the API:

```
bazzctl logs api
```

Stream logs in real-time:

```
bazzctl logs api --follow
```

Run a query inside the database:

```
bazzctl exec db psql -U bazzctl -d showcase -c "SELECT count(*) FROM visitors;"
```

Run a command on the VM host (not inside the container):

```
bazzctl exec --vm db uname -a
```

### Shut it down

```
bazzctl down
```

To also remove host-side volume data:

```
bazzctl down --volumes
```

## 4. Use Your Own Compose File

Create a `docker-compose.yml` in your project directory:

```yaml
services:
  web:
    image: nginx:latest
    ports:
      - "8080:80"
```

Then:

```
bazzctl up
```

bazzctl derives the project name from the directory, just like
Docker Compose. State is stored per-project, so you can run
multiple projects simultaneously.

## 5. What's Next

- Read the [Architecture](Architecture.md) overview to understand
  how bazzctl works
- See [Compose Parser](Compose-Parser.md) for the full list of
  supported fields
- Check [VM Lifecycle](VM-Lifecycle.md) to understand what happens
  during `bazzctl up` and `bazzctl down`
- Review [Platform Support](Platform-Support.md) for macOS-specific
  notes and performance expectations
