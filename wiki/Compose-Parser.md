# Compose Parser

## Overview

The compose parser lives in `src/compose/parser.rs` and `src/compose/types.rs`.
It reads a `docker-compose.yml`, deserializes it into typed Rust structs, and
validates it.

## Parsing

Uses `serde_yaml` with `#[serde(untagged)]` enums to handle Docker Compose's
polymorphic fields:

- **`environment`** — accepts both `["KEY=VALUE"]` list and `{KEY: VALUE}` map
- **`depends_on`** — accepts both `["db"]` list and `{db: {condition: ...}}` map
- **`command`** — accepts both `"nginx -g 'daemon off;'"` string and `["nginx", "-g"]` list

Unknown fields are silently ignored via serde's default behavior (no
`deny_unknown_fields`). This means `build`, `deploy`, `secrets`, etc.
pass through without errors.

## Validation

After deserialization, the parser validates:

1. **Image required** — every service must have an `image` field
2. **No duplicate host ports** — two services cannot bind the same host port
3. **No circular dependencies** — `depends_on` must form a DAG

## Topological Sort

Boot order is resolved using Kahn's algorithm, which produces services
in "waves" — groups of services that can be provisioned concurrently:

```
Input:
  web depends_on [api]
  api depends_on [db]
  cache (independent)

Output waves:
  Wave 1: [db, cache]     ← provision concurrently
  Wave 2: [api]           ← after wave 1
  Wave 3: [web]           ← after wave 2
```

The orchestrator provisions each wave sequentially. Within a wave,
services are provisioned concurrently using `FuturesUnordered`.

## Project Name

Derived from the parent directory of the compose file, matching
Docker Compose behavior. For example, if the compose file is at
`/home/user/myproject/docker-compose.yml`, the project name is `myproject`.
