# Miru Agent

<p align="center">
  <a href="https://github.com/mirurobotics/agent/actions/workflows/ci.yml"><img src="https://github.com/mirurobotics/agent/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/mirurobotics/agent/releases/latest"><img src="https://img.shields.io/github/v/release/mirurobotics/agent" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache_2.0-blue" alt="License"></a>
</p>

The Miru Agent is a Rust binary that runs on devices (robots), manages configuration deployments, reports device state, and communicates with the Miru backend over HTTP and MQTT.

For detailed documentation and usage instructions, please visit the [official documentation](https://docs.mirurobotics.com/docs/agent-sdk).

## Repository structure

```text
agent/
├── daemon/                 # Main binary (miru-agent)
│   ├── src/                #   Application source
│   ├── tests/              #   Integration tests (mirrors src/ structure)
│   └── build.rs            #   Build script (embeds git hash, validates version)
├── api/                    # OpenAPI specs and codegen config
├── build/                  # Docker, GoReleaser, release scripts
├── libs/                   # API crates (src/models/ is generated, do not edit)
│   ├── backend-api/        #   Backend API client
│   ├── device-api-v02/     #   Device API v0.2 server
│   └── device-api-v03/     #   Device API v0.3 server
├── scripts/                # Dev tooling (test, lint, coverage, etc.)
└── testdata/               # Test fixtures
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for a deeper explanation of how things fit together.

## Prerequisites

- Rust stable (see `rust-version` in `Cargo.toml` for current MSRV)
- Optional for linting: cargo-machete, cargo-audit
- Optional for coverage: cargo-llvm-cov

## Building

```bash
cargo build -p miru-daemon            # debug
cargo build -p miru-daemon --release  # release
```

## Testing

```bash
cargo test
cargo test --package miru-daemon
RUST_LOG=off cargo test --package miru-daemon
```

Ordinary Cargo tests require no custom features or logging environment.
`RUST_LOG=off` suppresses log output.

The main suite in `daemon/tests/mod.rs` is an external integration target that
exercises the ordinary library's public APIs; cases needing private access live
in `*_tests.rs` files beside the source under `daemon/src/`. See `AGENTS.md` § Testing
for fixture rules and `#[serial]` conventions.

### Coverage gates

```bash
./scripts/covgate.sh
```

The script runs rusttools' `lint-imports covgate`, which runs the tests with `cargo-llvm-cov`. Each directory under `daemon/src` with measured files is a module, gated on its own files only. It fails a module below its `.covgate` minimum (80% without one) or more than 1pp above it, and any `.covgate` under 80, the floor that `min_coverage` in `rusttools.toml` can raise. Generated files don't count. `./scripts/covgate.sh --update` raises `.covgate` files to current coverage.

## Linting

```bash
./scripts/lint.sh
```

Run `cargo update` first to refresh `Cargo.lock`. Runs rusttools' `lint-imports lint` as configured in `rusttools.toml`: the custom linter, `cargo fmt`, unused dependency checks (machete), security audit, and clippy with `-D warnings`. Pass `--no-fix` to only check, as CI does.

## CI/CD

The **CI** workflow (`ci.yml`) runs on pull requests, the merge queue, pushes to `release/*`, a nightly schedule on `main`, and manual dispatch. It does not rerun on every push to `main`, since the merge queue tests each merge first. The **Refresh Caches** workflow (`refresh-caches.yml`) reruns it when a merge changes a file the Rust cache keys depend on, so later runs don't wait for the nightly run to refresh the caches. See the workflow file for the current job list.

The **Builder** workflow (`builder.yml`) builds and pushes the builder Docker image to GHCR when `build/Dockerfile.builder` changes.

The **Release** workflow (`release.yml`) triggers on git tags, runs CI, then builds via GoReleaser.

## Releasing

Releases are tag-triggered. GoReleaser cross-compiles for x86_64 and aarch64 Linux and produces `.deb` packages. The build script (`daemon/build.rs`) validates that the git tag matches the version in `Cargo.toml`.

## Further reading

- [ARCHITECTURE.md](ARCHITECTURE.md) — System design, invariants, cross-cutting conventions
- [AGENTS.md](AGENTS.md) — Conventions for AI coding agents
- [Official documentation](https://docs.mirurobotics.com/docs/agent-sdk) — User-facing docs
