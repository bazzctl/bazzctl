# VM Lifecycle

## States

```
[Not Exists] ──provision──▶ [Running]
                               │
                          ┌────┴────┐
                          ▼         ▼
                     [Unhealthy]  (crash)
                          │         │
                          ▼         ▼
                     [Running]   [Stale]
                          │         │
                     destroy    down cleanup
                          │         │
                          ▼         ▼
                     [Not Exists] [Not Exists]
```

## Provisioning (`bazzctl up`)

For each service, in boot-order:

1. **Allocate SSH port** from the global port registry
2. **Create overlay disk** — `qemu-img create -b base.qcow2 -F qcow2 overlay.qcow2`
3. **Generate cloud-init ISO** — render Tera templates, produce ISO with `cloud-localds` (Linux) or `mkisofs` (macOS)
4. **Launch QEMU** — daemonized process with port forwards, PID file
5. **Wait for SSH** — poll with `russh` connect, 120s timeout
6. **Wait for healthcheck** — if defined, poll by running `docker exec` with the healthcheck test command
7. **Save VmHandle** — serialize to `handle.json` in state directory

If provisioning fails for a service, already-running VMs are left alive.
bazzctl reports the failure and exits with status 1.

## Re-run Behavior

If `bazzctl up` detects existing VMs for the project (handle.json files
in the state directory), it destroys them all before re-provisioning.
This is an implicit recreate — like `docker compose up --force-recreate`.

## Destruction (`bazzctl down`)

For each VM handle found in the project state directory:

1. **SSH docker stop** — best-effort, may fail if VM is crashed
2. **Kill QEMU** — `SIGTERM` to PID from PID file
3. **Clean up files** — overlay disk, cloud-init ISO, PID file, handle.json
4. **Release port** — remove entry from global port registry

With `--volumes`, also removes the project state directory entirely.

## Status Detection (`bazzctl ps`)

1. Check if QEMU PID is alive (`kill(pid, 0)`)
2. If alive and healthcheck defined: SSH into VM, run `docker inspect --format '{{.State.Health.Status}}'`
3. Map to status: `running`, `unhealthy`, `exited`

## Purge (`bazzctl purge`)

The purge command performs a complete cleanup of all bazzctl data:

1. **Tear down all projects** — discovers project directories, destroys
   VMs, releases ports (same as running `bazzctl down` for every project)
2. **Kill orphaned QEMU processes** — scans for `qemu-system-x86_64`
   processes whose command line references the bazzctl data directory
   and sends SIGKILL. This catches VMs that survived a crash or whose
   handle.json was deleted.
3. **Remove bazzctl podman machine** — if `podman` is installed, stops
   and removes the machine named `bazzctl` (best-effort, ignored if
   no such machine exists)
4. **Delete data directory** — removes the entire bazzctl data directory
   including base images, SSH keys, and port registry

With `--force`, the confirmation prompt is skipped.

Purge is a destructive, non-reversible operation. The base image must
be re-downloaded on the next `bazzctl up`.
