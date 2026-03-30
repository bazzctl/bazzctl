# Platform Support

## Supported Platforms

| Platform | Architecture | QEMU Mode | Performance |
|----------|-------------|-----------|-------------|
| Linux x86_64 | x86_64 | KVM (native) | ~5 min |
| macOS Intel | x86_64 | HVF (near-native) | ~10 min |
| macOS Apple Silicon | aarch64 | TCG (emulated) | ~30 min |

## How It Works

bazzctl uses the same QEMU binary on all platforms. Platform differences
are handled at runtime:

### Binary Discovery

bazzctl finds QEMU via PATH lookup using the `which` crate — there are
no hardcoded paths. Typical install locations are:
- **Linux**: `/usr/bin/qemu-system-x86_64` (via `apt`)
- **macOS Intel**: `/usr/local/bin/qemu-system-x86_64` (via Homebrew)
- **macOS Apple Silicon**: `/opt/homebrew/bin/qemu-system-x86_64` (via Homebrew)

### Acceleration

| Platform | QEMU Flag | Effect |
|----------|-----------|--------|
| Linux | `-accel kvm` | Uses kernel KVM module for native x86_64 |
| macOS Intel | `-accel hvf` | Uses Apple Hypervisor Framework |
| macOS Apple Silicon | (none, TCG default) | Full software emulation of x86_64 |

On Apple Silicon, QEMU cannot use HVF for x86_64 guests because HVF
only accelerates guests matching the host architecture (ARM64). The
Bazzite image is always x86_64, so TCG software emulation is used.

**Note:** The provisioning times above reflect cached runs. The first
run downloads the pre-built Bazzite image from GitHub Releases, which
adds download time on top of these numbers.

### Cloud-Init ISO Generation

| Platform | Tool | Package |
|----------|------|---------|
| Linux | `cloud-localds` | `cloud-image-utils` |
| macOS | `mkisofs` | `cdrtools` (Homebrew) |

Both produce equivalent ISO9660 images with the `cidata` volume label.

### Data Directory

| Platform | Path |
|----------|------|
| Linux | `~/.local/share/bazzctl/` |
| macOS | `~/Library/Application Support/bazzctl/` |

Resolved automatically by the `dirs` crate.

### Prerequisite Error Messages

When tools are missing, bazzctl shows platform-appropriate install
instructions:

**Linux:**
```
missing required tools:
  - qemu-system-x86_64: Install QEMU: sudo apt install qemu-system-x86
  - cloud-localds: Install cloud-image-utils: sudo apt install cloud-image-utils
```

**macOS:**
```
missing required tools:
  - qemu-system-x86_64: Install QEMU: brew install qemu
  - mkisofs: Install cdrtools: brew install cdrtools
```

## Process Management

Both platforms use POSIX `kill()` for QEMU process management. QEMU
runs with `-daemonize` and writes a PID file. bazzctl sends `SIGTERM`
to shut down VMs.

## What About Windows?

Not supported. Windows lacks POSIX process management, has a different
QEMU distribution model, and would require significant platform-specific
work. Contributions welcome.
