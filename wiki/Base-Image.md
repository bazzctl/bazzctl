# Base Image

## Overview

bazzctl uses a pre-built Bazzite-based qcow2 disk image as the base for all VMs.
The image is built externally and published to GitHub Releases as split parts
(due to GitHub's 2 GB per-file limit). On first run, bazzctl downloads the parts,
reassembles them into a single qcow2, and caches the result for subsequent uses.

## Cache Location

| Platform | Path |
|----------|------|
| Linux | `~/.local/share/bazzctl/images/bazzite-docker.qcow2` |
| macOS | `~/Library/Application Support/bazzctl/images/bazzite-docker.qcow2` |

If the cached image exists, `bazzctl up` skips the download entirely.
Use `bazzctl build` to force a re-download.

## Download Pipeline

### Source

Parts are hosted at:

```
https://github.com/bazzctl/bazzctl-image/releases/latest/download
```

Split part filenames follow the pattern `disk.qcow2.partXX`:

- `disk.qcow2.partaa`
- `disk.qcow2.partab`
- `disk.qcow2.partac`
- `disk.qcow2.partad`

### Download

Each part is fetched with:

```
curl -L -o <path> -# --fail <url>
```

Parts are downloaded sequentially. When a part returns HTTP 404, bazzctl
stops — there are no more parts to fetch.

If no parts download successfully, bazzctl exits with an error.

### Reassembly

Downloaded parts are concatenated in order into a single
`bazzite-docker.qcow2` at the cache path. Temporary part files are
deleted after reassembly.

## Rebuilding

`bazzctl build` re-downloads the image even if a cached copy exists
(force mode). This is useful to pick up new upstream Bazzite releases.

## Overlay Disks

Each VM gets its own copy-on-write overlay:

```
qemu-img create -f qcow2 -b base.qcow2 -F qcow2 overlay-web.qcow2 20G
```

This means VMs start instantly from the cached base — only differences
are written to the overlay. The overlay is deleted when the VM is
destroyed with `bazzctl down`.

## Why Bazzite?

The base image is a pre-built Bazzite x86_64 system with Docker and
cloud-init pre-installed, published as a GitHub Release. The x86_64
image is used on all platforms, including Apple Silicon where it runs
under QEMU emulation. This is a deliberate choice — Bazzite is the
entire point of bazzctl.
