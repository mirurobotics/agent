// standard crates
use std::env;

// internal crates
use miru_daemon::cli;
use miru_daemon::disk;
use miru_daemon::logs;
use miru_daemon::privilege;
use miru_daemon::provisioning::{check, display, provision, reprovision};
use miru_daemon::startup;
use miru_daemon::version;

fn main() {
    let cli_args = cli::Args::parse(&env::args().collect::<Vec<String>>());

    if cli_args.display_version {
        println!("{}", version::format());
        return;
    }

    display::enable_ansi();

    if let Err(err) = privilege::verify_effective_user("miru") {
        eprintln!("miru-agent: {err}");
        std::process::exit(1);
    }

    let layout = disk::Layout::default();

    if let Some(provision_args) = cli_args.provision_args {
        if provision_args.check {
            std::process::exit(check::run(&layout));
        }

        let exit_code = startup::run_to_exit_code(provision::run(&layout, provision_args));
        std::process::exit(exit_code);
    }

    if let Some(reprovision_args) = cli_args.reprovision_args {
        let exit_code = startup::run_to_exit_code(reprovision::run(&layout, reprovision_args));
        std::process::exit(exit_code);
    }

    #[cfg(windows)]
    if !cli_args.console {
        std::process::exit(startup::run_as_service());
    }

    let log_options = logs::Options::default();
    std::process::exit(startup::run_in_foreground(&layout, log_options));
}
