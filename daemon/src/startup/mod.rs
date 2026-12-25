// standard crates
use std::future::Future;

// internal crates
use crate::disk::Layout;
use crate::logs;
use crate::shutdown::RunOutcome;

mod foreground;
#[cfg(windows)]
mod service;

const EXIT_SUCCESS: i32 = 0;
const EXIT_FAILURE: i32 = 1;

pub fn run_agent(console: bool, layout: &Layout, log_options: logs::Options) -> i32 {
    #[cfg(windows)]
    if !console {
        return service::run();
    }
    let _ = console;
    run_to_exit_code(foreground::run(layout, log_options))
}

pub fn run_to_exit_code(command: impl Future<Output = RunOutcome>) -> i32 {
    let runtime = new_runtime();
    match runtime.block_on(command) {
        RunOutcome::Completed => EXIT_SUCCESS,
        RunOutcome::Failed => {
            runtime.shutdown_background();
            EXIT_FAILURE
        }
    }
}

fn new_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime")
}

#[cfg(test)]
mod tests;
