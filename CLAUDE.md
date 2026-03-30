# bazzctl Development Guidelines

Auto-generated from all feature plans. Last updated: 2026-03-27

## Active Technologies
- Rust 2021 edition (unchanged) + Same as feature 001 — no new crates. Platform detection uses `std::env::consts::OS` and `std::env::consts::ARCH`. (002-macos-support)
- Platform-conditional data directory — macOS: `~/Library/Application Support/bazzctl/`, Linux: `~/.local/share/bazzctl/` (002-macos-support)

- Rust 2021 edition + clap 4 (CLI), tokio 1 (async), serde/serde_yaml/serde_json (serialization), tera 1 (templating), russh 0.44 (SSH), anyhow/thiserror (errors), tracing (logging), indicatif (progress), uuid (IDs), tempfile (temp files) (001-bazzctl-container-orchestration)

## Project Structure

```text
src/
tests/
```

## Commands

cargo test [ONLY COMMANDS FOR ACTIVE TECHNOLOGIES][ONLY COMMANDS FOR ACTIVE TECHNOLOGIES] cargo clippy

## Code Style

Rust 2021 edition: Follow standard conventions

## Recent Changes
- 002-macos-support: Added Rust 2021 edition (unchanged) + Same as feature 001 — no new crates. Platform detection uses `std::env::consts::OS` and `std::env::consts::ARCH`.

- 001-bazzctl-container-orchestration: Added Rust 2021 edition + clap 4 (CLI), tokio 1 (async), serde/serde_yaml/serde_json (serialization), tera 1 (templating), russh 0.44 (SSH), anyhow/thiserror (errors), tracing (logging), indicatif (progress), uuid (IDs), tempfile (temp files)

<!-- MANUAL ADDITIONS START -->
<!-- MANUAL ADDITIONS END -->
