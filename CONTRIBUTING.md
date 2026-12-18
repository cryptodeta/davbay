# Contributing to davbay

Thank you for your interest in contributing to **davbay**!

## Standards

- **Zero `unsafe` code**: `#![forbid(unsafe_code)]` is enforced across the workspace.
- **Formatting**: Run `cargo fmt --all` before committing.
- **Linting**: All code must pass `cargo clippy --workspace --all-targets -- -D warnings`.
- **Testing**: Every protocol parser, store behavior, and HTTP handler change must include unit or integration tests (`cargo test --workspace`).
- **RFC Compliance**: Reference the relevant RFC section (RFC 4918, RFC 4791, RFC 6352, RFC 5545, RFC 6350, RFC 6578, RFC 3744) in PR descriptions and code comments when implementing WebDAV behaviors.

## Local Workflow

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
