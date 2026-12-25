// standard crates
use std::env;

// internal crates
use miru_daemon::cli;
use miru_daemon::disk::Layout;
use miru_daemon::logs;
use miru_daemon::startup;

fn main() {
    let cli_args = cli::Args::parse(&env::args().collect::<Vec<String>>());
    let exit_code = startup::run(
        cli_args,
        "miru",
        &Layout::default(),
        logs::Options::default(),
    );
    std::process::exit(exit_code);
}
