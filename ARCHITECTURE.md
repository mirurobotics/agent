# Architecture

This document describes the high-level architecture of the Miru Agent. It records what the code alone doesn't show: the invariants and the conventions every module follows. The code itself says what each module does.

## Bird's Eye View

The agent is a Rust binary that runs on customer devices (robots). It solves one core problem: keeping device configurations in sync with what the user defined in the Miru platform. It pulls configuration deployments from the control plane, applies them to a target directory on disk, and reports status back. It also serves a local Device API so that on-device applications can query and act on the device state.

The binary has two mutually exclusive modes, selected at startup:

- **Provision mode** (`--provision`): activates a new device by registering it with the control plane and writing its identity and auth files to disk. `--check` instead reports, offline, whether the device is provisioned.
- **Agent runtime mode** (default): loads settings and shared state (`AppState`), starts the background workers and the Device API server, and runs until a shutdown signal. On Windows it runs as a service unless `--console` is passed.

## Architectural Invariants

- **Provision and runtime are mutually exclusive.** They share no runtime state; provision writes the files that runtime later reads.
- **All control-plane HTTP goes through `http::Client`.** No module uses raw reqwest.
- **Shutdown ordering matters.** `AppState::shutdown()` stops each component before the ones it depends on, with one tolerated exception: the scanner's sinks may write into an uploader or deleter that has already stopped, and they log a warning instead of failing.
- **Generated code is never hand-edited.** `libs/backend-api` and the `libs/device-api-vNN` crates are generated from the specs in `api/specs/`, vendored from [`mirurobotics/openapi`](https://github.com/mirurobotics/openapi): change the specs there, copy them here, and run `api/regen.sh`, so the agent never drifts from the published contract.
- **Each Device API version owns its generated crate.** `server/v02`, `server/v03` and so on are the only importers of their `device-api-vNN` crate; code that builds no wire type lives in `server/` and is shared, so a new version can't leak into an old one.
- **Tests exercise ordinary production behavior.** Production algorithms and client construction are identical in normal and test builds; tests control dependencies and time. See `AGENTS.md` § Testing.
- **The agent has no direct database.** All persistence is file-based; the control plane owns the database.
- **The agent always runs persistently.** It exits only on a shutdown signal or a fatal startup error.
- **The Device API never listens beyond the device.** TCP binds only to loopback.
- **State that survives an upgrade changes only by adding fields.** Files that `reset` keeps, such as the calibration queue and latest store, stay readable by newer agents and by an agent rolled back to.

## Cross-Cutting Concerns

**Error handling.** Each module defines its errors in an `errors.rs` file, implementing the shared `Error` trait; aggregating enums use `impl_error!`.

**Actors.** Stateful components such as the syncer, token manager, caches and uploaders are actors: a single-threaded `*_impl` module holds the logic, a worker task runs it, and callers talk to it through a shared handle.

**Graceful shutdown.** OS signals, and the service stop on Windows, resolve one shutdown future; a broadcast channel then tells every worker and server to drain in-flight work and exit.

**Device API access.** The Unix socket (Unix only) is unauthenticated and protected by its file permissions. The loopback TCP listener (on by default only on Windows) requires a bearer token published in a discovery file.

**Time.** The robot's system clock isn't trusted: use `clock`'s monotonic time or the server time from control-plane responses, because device clocks are often wrong.

**Authentication.** The device signs in with its RSA key and gets a JWT, which `authn` refreshes in the background and `http::Client` attaches to every request.

**Storage.** `disk::Layout` defines where state lives (`/var/lib/miru/` on Linux, `%ProgramData%\Miru\Agent` on Windows). Directory permissions, not per-file modes, keep state and logs private.
