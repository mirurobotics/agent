// standard crates
use std::future::Future;

// internal crates
use crate::cli;
use crate::disk::Layout;
use crate::logs;
use crate::privilege;
use crate::provisioning::{check, display, provision, reprovision};
use crate::shutdown::RunOutcome;
use crate::version;

mod foreground;
#[cfg(windows)]
mod service;
#[cfg(windows)]
pub use self::service::run_as_service;

const EXIT_SUCCESS: i32 = 0;
const EXIT_FAILURE: i32 = 1;

pub fn run(args: cli::Args, user: &str, layout: &Layout, log_options: logs::Options) -> i32 {
    if args.display_version {
        println!("{}", version::format());
        return EXIT_SUCCESS;
    }

    display::enable_ansi();

    if let Err(err) = privilege::verify_effective_user(user) {
        eprintln!("miru-agent: {err}");
        return EXIT_FAILURE;
    }

    if let Some(provision_args) = args.provision_args {
        if provision_args.check {
            return check::run(layout);
        }
        return run_to_exit_code(provision::run(layout, provision_args));
    }

    if let Some(reprovision_args) = args.reprovision_args {
        return run_to_exit_code(reprovision::run(layout, reprovision_args));
    }

    #[cfg(windows)]
    if !args.console {
        return run_as_service();
    }

    run_in_foreground(layout, log_options)
}

pub fn run_in_foreground(layout: &Layout, log_options: logs::Options) -> i32 {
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
