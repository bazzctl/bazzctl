# Port Registry

## Problem

Each VM needs a unique SSH port on the host for bazzctl to connect.
When multiple projects run simultaneously, their port allocations
could collide.

## Solution

A global JSON file tracks all SSH port allocations across all projects:

| Platform | Path |
|----------|------|
| Linux | `~/.local/share/bazzctl/port-registry.json` |
| macOS | `~/Library/Application Support/bazzctl/port-registry.json` |

## Format

```json
{
  "entries": {
    "myproject:web": {
      "port": 52200,
      "pid": 12345,
      "project": "myproject",
      "service": "web"
    },
    "myproject:db": {
      "port": 52201,
      "pid": 12346,
      "project": "myproject",
      "service": "db"
    },
    "other-project:api": {
      "port": 52202,
      "pid": 12400,
      "project": "other-project",
      "service": "api"
    }
  }
}
```

## Port Range

SSH ports are allocated from **52200 to 53200** (1000 ports). This
supports up to 1000 concurrent VMs across all projects.

## Allocation

When provisioning a VM:

1. Load the registry with a shared file lock
2. Clean up stale entries (PID no longer running)
3. Find the first unused port in the range
4. Verify the port is free at the OS level (TCP bind check on 127.0.0.1)
5. Write the allocation with an exclusive file lock

## Release

When destroying a VM (`bazzctl down`):

1. Remove the entry for `project:service`
2. Save the registry

## Stale Cleanup

On each allocation, entries whose PID is no longer alive (`kill(pid, 0)`)
are automatically removed. This handles projects that crashed without
running `bazzctl down`.

## OS-Level Conflict Prevention

In addition to registry-based tracking, every candidate port is verified
to be free at the OS level by attempting a TCP bind on `127.0.0.1:port`.
This catches conflicts that the registry alone cannot detect:

- Orphaned QEMU processes from a crashed `bazzctl` invocation
- External services that happen to use a port in the 52200-53200 range
- Ports held by VMs from earlier waves in the same `bazzctl up` run

If a port is occupied, the allocator skips it and tries the next one.
Existing allocations are also checked: if a service's previously
allocated port is no longer free, the entry is dropped and a fresh
port is assigned.

## Concurrency Safety

File locking (`flock` via the `fs2` crate) ensures that two simultaneous
`bazzctl up` commands in different directories don't allocate the same port.
