# Miru Agent

`ARCHITECTURE.md` covers the system design, its invariants and cross-cutting conventions; read it first.

## Project conventions

Group imports under `// standard crates`, `// internal crates` and `// external crates`, in that order.

Call the backend the control plane in code, comments, logs and docs, not "Miru": Miru is the whole system ([agent#456](https://github.com/mirurobotics/agent/pull/456#discussion_r4522530489)).

Keep an actor's `*_impl` module private to its parent module: callers import the actor's handle module and the names its parent re-exports, never a `*_impl` path ([agent#447](https://github.com/mirurobotics/agent/pull/447#discussion_r4520743816)).

### Device API conversions

Each Device API version has its own `daemon/src/server/vNN/`. Its `handlers.rs` doesn't convert wire types: response conversions live in `response.rs`, request conversions in `request.rs` ([agent#383](https://github.com/mirurobotics/agent/pull/383#discussion_r4363970314)), and enum conversions are hand-written `From` impls in `enums.rs` ([agent#489](https://github.com/mirurobotics/agent/pull/489#discussion_r4579822780)).

Stores return the domain type, such as a calibration as a `Report`, not a type shaped for one route; the service or the response conversion picks what the route needs ([agent#421](https://github.com/mirurobotics/agent/pull/421#discussion_r4521100113), [agent#421](https://github.com/mirurobotics/agent/pull/421#discussion_r4521188885)).

### Error handling

Error types derive `thiserror::Error` and implement `crate::errors::Error`; enums that aggregate other errors use `impl_error!`.

Don't add a trait method for a failure only one module reacts to. Give the failure its own error variant and match it in that module ([agent#393](https://github.com/mirurobotics/agent/pull/393#discussion_r4368553524)).

### Enum conventions

- **Mirrors a `backend_api` enum**: `impl_status_enum!` (`daemon/src/models/status.rs`) with `backend_type` and `unknown_backend`.
- **Local wire or config enum**: `impl_status_enum!` without those two. Parsing is case-sensitive and rejects non-strings by default; add `display`, `aliases`, `case_insensitive` or `on_non_string` only as needed.
- **Error enum**, or one that carries data or converts one way, like `errors::Code`: never `impl_status_enum!`.
- **No wire contract**: plain derives.

Give each `impl_status_enum!` enum a hand-written `StatusEnumFixture` table and `status_enum_tests!` in its integration test file, so a slip in the macro's mapping fails a test.

## Testing

The test command is `cargo test`, with no feature flags or `RUST_LOG` needed. AI agents don't run it, the linter or the coverage gate locally: push and fix failures from the CI logs. One-off checks outside the regular suite, such as benchmarks or spikes, may run locally.

- Test public behavior in `daemon/tests/`, which mirrors `daemon/src/`. Declare new test modules in their parent `mod.rs`, or they silently don't run.
- When a test file in `daemon/tests/` goes over the `filelen` limit, move groups of its tests to `<file>_<topic>.rs` beside it, not to a folder. Declare each in `<file>.rs` with `#[path = "<file>_<topic>.rs"]`, so it can `use super::*` for shared fixtures. Inside an inline module, put `#[path = "."]` on that module too. Keep tests that belong together in one topic file, not one file per function ([agent#768](https://github.com/mirurobotics/agent/pull/768)).
- Test private code in `<file>_tests.rs` beside its source file, never inline, however short: inline tests count toward the module's coverage. Declare it at the bottom of the source file with `#[cfg(test)]`, `#[path = "<file>_tests.rs"]` and `mod tests;`. For a `mod.rs`, use `tests.rs`, which needs no `#[path]`. If one file can't hold the tests, give each group its own `<file>_<topic>_tests.rs` rather than a folder.
- Tests that initialize global logging get their own process, as in the `logs_init_*` targets.
- Production algorithms and client construction must be the same code in normal and test builds; tests control dependencies and time. Use `#[cfg(test)]` only to add inspection or state setup, private or `pub(crate)`.
- Put reusable fixtures in `daemon/tests/test_utils/`. Unit tests see only the subset in its `unit.rs`, whose header has the path rules shared fixtures must follow.
- Add `#[serial]` to a test that uses a fixed path or other global state, since tests run in parallel.
- Gate a test with `#[cfg(unix)]` only when it asserts Unix semantics such as mode bits or symlinks, so the rest also run in the `windows-check` CI job. To deny access, use `make_unreadable` or `make_read_only` from `test_utils::filesys::access`.
- `/`-rooted literals are portable in `File::new` and `Dir::new`. Build a raw `PathBuf` that will be compared or displayed with `test_utils::filesys::abs_path`.
- Route tests in `daemon/tests/server/vNN/handlers*.rs` check the API contract only: status codes and response or error bodies. What a service does with a request, such as how a report is stored, belongs in the service tests ([agent#383](https://github.com/mirurobotics/agent/pull/383#discussion_r4364316671)).
- The real-GCS and real-S3 upload tests fail without the cloud credentials CI sets. CI skips them on Dependabot and fork PRs, which can't get credentials, but runs them in the merge queue.

### Coverage gates

CI gates each directory under `daemon/src` on the coverage of its own files. The minimum is its `.covgate` value, or 88% without one; a `.covgate` more than 1pp below coverage also fails, so raise it to the coverage CI prints. No `.covgate` may be under 88 and no directory can be exempt: write tests instead. Lowering one needs a person's review.

## Linting

- `rusttools.toml` configures the linter. [rusttools' README](https://github.com/mirurobotics/rusttools#usage) says what each rule checks and where its `// lint:allow(<rule>)` marker goes.

## Common tasks

### Adding or changing an API endpoint

1. Change the spec in [`mirurobotics/openapi`](https://github.com/mirurobotics/openapi), then copy the released spec into `api/specs/`.
2. Run `api/regen.sh`, which replaces `src/models/` in `libs/backend-api/` and each `libs/device-api-vNN/`. Never edit those by hand.
3. Update the agent source to use the new or changed types.
