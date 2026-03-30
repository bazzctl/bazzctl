# bazzctl Wiki

Welcome to the bazzctl wiki. This documents the internals and architecture
of bazzctl for contributors and curious users.

## Start Here

- [Getting Started](Getting-Started.md) — Install prerequisites, set up bazzctl, and run your first stack

## Internals

- [Architecture Overview](Architecture.md) — How bazzctl is structured
- [VM Lifecycle](VM-Lifecycle.md) — From `bazzctl up` to running containers
- [Compose Parser](Compose-Parser.md) — How docker-compose.yml is parsed
- [Cloud-Init Pipeline](Cloud-Init.md) — How VMs are initialized
- [Base Image](Base-Image.md) — How the Bazzite base image is prepared
- [Port Registry](Port-Registry.md) — How concurrent projects avoid port collisions
- [Platform Support](Platform-Support.md) — Linux and macOS differences
