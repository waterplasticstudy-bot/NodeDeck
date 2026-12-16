# Contributing to NodeDeck

Start with the [engineering rules](./docs/ENGINEERING_RULES.md), [module index](./docs/MODULE_INDEX.md) and [build instructions](./README_EN.md).

## Project boundaries

- Keep pure models, constants, calculations, audit and offline export logic in `crates/nodedeck-domain`. Keep network, process and storage access in `crates/nodedeck-core`.
- Register typed commands in `crates/nodedeck-desktop/src/commands.rs` and provide a memory-only demo path. Keep `frontend/src/types/ipc.ts`, `models.ts` and `frontend/src/services/api.ts` aligned. Extend the IPC round-trip test when adding commands.
- Share visual tokens through `frontend/src/shell.css`. Reuse common controls, keyboard behavior, disabled states and error handling across screens.
- Update the module index and affected source checksums with each public change.

## Verification

Use the README commands to build frontend assets, run strict Clippy, run all workspace tests and build Debug and Release. Each crate enforces `#![deny(dead_code, unused_imports)]`. Remote Python and POSIX scripts use UTF-8 with LF line endings.

Run interactive checks with `--demo`. Test fixtures use RFC 5737 addresses and example domains. Keep personal config, browser data, exports and private keys outside the repository. Bind local services and tunnels to loopback.
