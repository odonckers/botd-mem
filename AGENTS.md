# memd

Follow [odonckers/conventions](https://github.com/odonckers/conventions) for the rules every odonckers repository shares. This file adds only this project's own.

The Rust binary `botd-mem` is the memory server [botd](https://github.com/odonckers/botd) uses by default, built on botd's `botd-memory-server` package. See the [planned Blood service](README.md#planned-blood-service) for the future boundary.

## Rules

- Only the memory protocol, through `botd-memory-server`. No reading botd's files, database or configuration. The memory protocol and Priming are specified in botd (`docs/specs/`); a change a client could observe goes there first.
- Its own paths under the name `botd-mem` (`src/paths.rs`) and its own `config.toml` (parsed by `memlib::config`). Every key is documented in `README.md`, and an unknown key is an error.
- The reusable store lives in [memlib](https://github.com/odonckers/memlib). Each memory is a Markdown file a person can read and edit. The index is a cache, built again from the files.
- Ids and `POLICY_VERSION` keep the `botmemd` prefix from the old name, so existing memories keep their ids. Never change them.
- No process of its own besides `botd-mem serve`, and no network: one owner-only Unix socket.

## Rust checks

Use a standalone checkout and run `rustup toolchain install`. Cargo fetches the pinned memlib and botd dependencies.

- `cargo test --locked`: unit tests, the socket tests in `tests/daemon.rs` and the manual page check.
- `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings`.
- CI also runs botd's `botd memory check` against a real `botd-mem serve`, from the botd commit in `BOTD_REV` (`.github/workflows/ci.yml`).
- The manual pages in `man/man1/` are generated from `src/cli.rs`; rewrite them with `BOTD_MEM_BLESS=1 cargo test --test man` after changing a command, an option or its doc comment.

## When the Blood package lands

Keep the Rust, memory-check and conventions jobs. Add a separate Ubuntu 24.04
job using [botd's pinned installer](https://github.com/odonckers/botd/blob/bc6c7bf5b0d21567467d6c3769ec705e3e95a3e8/.github/workflows/botd-ci.yml).
Verify the Blood 0.0.22 archive checksum before extraction. Run `blood check`
and `blood test --engine vm` in the service package directory. Keep testing
the real socket and scoped access alongside the VM tests.
