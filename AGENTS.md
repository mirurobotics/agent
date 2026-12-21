# Miru Agent

Agent-specific conventions for AI coding agents. Read this before making changes.

## Key files

- `ARCHITECTURE.md` — system design, invariants and cross-cutting conventions. Read this first.
- `Cargo.toml` — workspace layout, shared dependencies, MSRV.
- `daemon/Cargo.toml` — binary package config, feature flags, dev dependencies.
- `daemon/src/main.rs` — entry point (provision vs runtime).
- `daemon/src/lib.rs` — module listing.

## Project conventions

### Import ordering

Every source file follows this order, with groups separated by a blank line and a comment:

```rust
// standard crates
use std::sync::Arc;

// internal crates
use crate::app::state::AppState;

// external crates
use tokio::sync::broadcast;
```

### Device API conversions

Handlers in `daemon/src/server/v02/handlers.rs` (one module per Device API version) don't convert wire types. Response conversions live in `server/v02/response.rs` and request conversions in `server/v02/request.rs` ([agent#383](https://github.com/mirurobotics/agent/pull/383#discussion_r4363970314)). Enum conversions are hand-written `From` impls in `server/v02/enums.rs` ([agent#489](https://github.com/mirurobotics/agent/pull/489#discussion_r4579822780)).

Stores return the domain type, such as a calibration as a `Report`, not a type shaped for one route; the service or the response conversion picks what the route needs ([agent#421](https://github.com/mirurobotics/agent/pull/421#discussion_r4521100113), [agent#421](https://github.com/mirurobotics/agent/pull/421#discussion_r4521188885)).

### Actor modules

An actor's `*_impl` module is private to its parent module: callers import the actor's handle module and the names its parent re-exports, never a `*_impl` path ([agent#447](https://github.com/mirurobotics/agent/pull/447#discussion_r4520743816)).

### Error handling

All error types derive `thiserror::Error` and implement the custom `crate::errors::Error` trait (defined in `daemon/src/errors/`). The trait provides default implementations for `code()`, `http_status()`, `params()`, and `is_network_conn_err()`. Aggregating enum errors use the `impl_error!` macro (also in `daemon/src/errors/`).

Don't add a trait method for a failure only one module reacts to. Give the failure its own error variant and match it in that module ([agent#393](https://github.com/mirurobotics/agent/pull/393#discussion_r4368553524)).

### Test visibility

Use ordinary `#[cfg(test)]` for additive test inspection and state setup, with
private or `pub(crate)` visibility. Put reusable fixtures in
`daemon/tests/test_utils/`. Production algorithms and client construction must
use the same code in normal and test builds; tests control dependencies and time.

### Enum conventions

Pick the enum facility by what the enum needs to do:

- **Backend-mirrored status enum** (has a `backend_api` twin) →
  `impl_status_enum!` (`daemon/src/models/status.rs`) with `backend_type` +
  `unknown_backend`. Generates the wire `Deserialize` (unknown→default),
  `variants()`, `as_str()`, the backend conversions, and inline serde + backend
  forward-compat tests.
- **Local wire/config enum with no backend twin** → `impl_status_enum!` local
  form (omit `backend_type`). Add `display: true`, `aliases: [...]`,
  `case_insensitive: true`, and/or `on_non_string: default` only as needed (e.g.
  `LogLevel`). These clauses default off, so the wire-strict, case-sensitive,
  non-string-rejecting behavior is the baseline.
- **Error enum** (`thiserror::Error` + `crate::errors::Error`) → `impl_error!`;
  never `impl_status_enum!`. Data-carrying / one-way enums like `errors::Code`
  (a `BackendError(String)` variant and a one-way `as_str()`) are excluded.
- **Internal/actor/config enum with no wire contract** → plain derives, no macro.

Each `impl_status_enum!` enum also gets a hand-written `StatusEnumFixture` table
and `status_enum_tests!` in its integration test file
(`daemon/tests/models/harnesses.rs`), so a slip in the macro's mapping fails a test.

### Terminology

Call the backend the control plane in code, comments, logs and docs, not "Miru": Miru is the whole system ([agent#456](https://github.com/mirurobotics/agent/pull/456#discussion_r4522530489)).

## Testing

AI agents: don't run the commands in this section or in Linting locally. Push the branch and let CI run them, then fix failures from the CI logs. They are documented here for humans and so you know what CI checks. One-off checks outside the regular suite, such as benchmarks or spikes, may run locally.

Ordinary Cargo tests are supported, with or without logging suppressed:

```bash
cargo test
cargo test --package miru-daemon
RUST_LOG=off cargo test --package miru-daemon
```

No custom feature or preconfigured `RUST_LOG` is required. Cargo discovers the
integration suite in `daemon/tests/mod.rs` and the separate `logs_init_smoke` and
`logs_init_locked` targets, which isolate logging initialization in their own
processes. Each integration target uses the ordinary library; integration
fixture imports use direct paths such as `crate::test_utils::...`.

The real-GCS and real-S3 upload tests need cloud credentials, which CI's test
jobs set, and fail without them. CI skips them on Dependabot and fork PRs,
which can't get the credentials, but not in the merge queue, which runs them
once the PR is approved.

Keep unit tests in inline `#[cfg(test)] mod tests` modules at the bottom of the
source files they test, not in separate files or nested test directories.
Shared fixtures stay in `daemon/tests/test_utils/`. `daemon/src/lib.rs` mounts the
curated unit-test subset `daemon/tests/test_utils/unit.rs` as `crate::test_utils`
(see that file's header for the path rules the shared sources must follow); the
library does not mount the integration suite.

Tests run in parallel by default. Tests that bind shared OS resources (e.g.,
`/tmp/miru.sock`) are annotated with `#[serial]` from the `serial_test` crate,
which serializes them relative to each other while leaving all other tests
parallel. When adding a test that uses a fixed path or other global state, add
`#[serial]` to that test function.

Gate a test with `#[cfg(unix)]` only when it asserts Unix-specific semantics
(mode bits, symlinks). Otherwise use a portable fixture so the test also runs
in the `windows-check` CI job; to deny access, use `make_unreadable` or
`make_read_only` from `test_utils::filesys::access`.
`File::new` and `Dir::new` normalize path components, so `/`-rooted literals are
fine for them on every platform; build a raw `PathBuf` fixture that will be
compared or displayed with `test_utils::filesys::abs_path`.

Integration test files in `daemon/tests/` mirror the `daemon/src/` module structure.

Route tests in `daemon/tests/server/v02/handlers.rs` check the API contract only: status codes and response or error bodies. What a service does with a request, such as how a report is stored, belongs in the service tests ([agent#383](https://github.com/mirurobotics/agent/pull/383#discussion_r4364316671)).

### Coverage gates

`scripts/covgate.sh` runs rusttools' `lint-imports covgate`. Each directory under `daemon/src` with measured files is a module, gated on its own files only. Its minimum is its `.covgate` value, or 80% without one, and a `.covgate` more than 1pp below coverage also fails. `scripts/covgate.sh --update` raises `.covgate` files to current coverage. When adding or modifying code, verify coverage still passes.

`RUST_LOG=off cargo llvm-cov --html --package miru-daemon` runs tests and writes an HTML report to `target/llvm-cov/html`.

## Linting

Run `cargo update` to refresh `Cargo.lock` before linting. Then run `scripts/lint.sh` for a full local lint pass, or `scripts/lint.sh --no-fix` to only check. It runs rusttools' `lint-imports lint`, the same command CI's `lint / rust-lint` job runs:
- The custom linter on `daemon/`: import groups, field-by-field assertions (4+ `assert_eq!` on fields of the same variable in a test function), and the rules [rusttools' README](https://github.com/mirurobotics/rusttools#usage) lists, except those in `rusttools.toml`'s `exclude` list. Each excluded rule comes off the list in its own PR once its findings are fixed. Suppress a finding with the `// lint:allow(<rule>)` marker the README describes.
  Until `funclen` comes off `exclude`, keep production functions at 50 lines or fewer, or mark the exception with `// lint:allow(funclen)`.
- `cargo fmt --package miru-daemon -- --check`
- `cargo machete`
- `cargo audit`
- `cargo clippy --package miru-daemon --no-deps --all-targets -- -D warnings`

## Generated code

`libs/backend-api/` and each `libs/device-api-vNN/` crate are auto-generated from OpenAPI specs. Do not edit by hand. Regenerate via `api/regen.sh`. Clippy warnings in generated code are expected and unrelated to agent source quality.

## Common tasks

### Adding a new module

1. Create `daemon/src/<module>/mod.rs` (and `errors.rs` if needed).
2. Add `pub mod <module>;` to `daemon/src/lib.rs`.
3. Add public-behavior tests under `daemon/tests/<module>/mod.rs` and declare the module in `daemon/tests/mod.rs`; place tests needing private access in a local `#[cfg(test)]` module.
4. Leave out `.covgate` to use the 80% default, or set it to the module's coverage from the CI covgate output.

### Adding or changing an API endpoint

1. Change the spec in [`mirurobotics/openapi`](https://github.com/mirurobotics/openapi), then copy the released spec into `api/specs/`.
2. Run `api/regen.sh` to regenerate client/server code in `libs/`.
3. Update the agent source to use the new or changed types.
