# Cloud-Init Pipeline

## Purpose

Each VM needs to be configured on first boot with:
- SSH authorized key (for bazzctl to connect)
- Service environment variables
- The `docker run` command to start the container

bazzctl uses [cloud-init](https://cloud-init.io/) for this. A seed ISO
is generated per-VM and attached as a drive to QEMU.

## Template Rendering

Two Tera templates in `cloud-init/` are rendered per service:

### meta-data.tera

```yaml
instance-id: {{ id }}
local-hostname: {{ name }}
```

### user-data.tera

```yaml
#cloud-config
users:
  - name: bazzite
    ssh_authorized_keys:
      - {{ ssh_pubkey }}
    sudo: ALL=(ALL) NOPASSWD:ALL
    shell: /bin/bash

write_files:
  - path: /etc/bazzctl/service.env
    content: |
      {% for env in environment -%}
      {{ env.key }}={{ env.value }}
      {% endfor %}
  - path: /etc/bazzctl/run.sh
    permissions: '0755'
    encoding: b64
    content: {{ run_script_b64 }}

runcmd:
  - curl -fsSL https://get.docker.com | sh
  - systemctl enable --now docker
  - usermod -aG docker bazzite
  - /etc/bazzctl/run.sh
```

The `docker run` command is not inlined in `runcmd`. Instead, bazzctl
builds a shell script containing the full `docker run` invocation,
base64-encodes it, and writes it to `/etc/bazzctl/run.sh` via
`write_files` with `encoding: b64`. This avoids YAML escaping issues
that arise from complex command lines with port mappings, volume mounts,
and environment flags. The final `runcmd` entry simply executes the
script after Docker is installed and the user is added to the docker
group.

## ISO Generation

The rendered files are written to the service's state directory, then
packaged into an ISO:

| Platform | Tool | Command |
|----------|------|---------|
| Linux | `cloud-localds` | `cloud-localds output.iso user-data meta-data` |
| macOS | `mkisofs` | `mkisofs -output output.iso -volid cidata -joliet -rock user-data meta-data` |

Both produce an ISO9660 filesystem with the `cidata` volume label, which
cloud-init recognizes as a NoCloud data source.

## QEMU Attachment

The ISO is attached to the VM as a raw read-only drive:

```
-drive file=cloudinit.iso,format=raw,readonly=on
```

On first boot, cloud-init reads the ISO, creates the `bazzite` user
with the SSH key, writes environment files, installs Docker, and
starts the container.
