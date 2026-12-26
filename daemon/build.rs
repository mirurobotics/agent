// build.rs
use std::error::Error;
use std::process::{Command, Output};

const GIT_COMMIT_HASH_KEY: &str = "MIRU_DAEMON_GIT_COMMIT_HASH";
const BUILD_DATE_KEY: &str = "MIRU_DAEMON_BUILD_DATE";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/");

    let build_date = execute("date", &["-u", "+%Y-%m-%dT%H:%M:%SZ"])?;
    let build_date = parse_stdout("date", build_date)?;
    println!("cargo:rustc-env={BUILD_DATE_KEY}={}", build_date.trim());

    let commit_hash = execute("git", &["rev-parse", "HEAD"])?;
    let commit_hash = parse_stdout("git", commit_hash)?;
    println!(
        "cargo:rustc-env={}={}",
        GIT_COMMIT_HASH_KEY,
        commit_hash.trim()
    );

    check_release_tag()
}

fn check_release_tag() -> Result<(), Box<dyn Error>> {
    let exact_tag = execute("git", &["describe", "--exact-match", "--tags", "HEAD"])?;
    if !exact_tag.status.success() {
        return Ok(());
    }
    let tag = parse_stdout("git", exact_tag)?;
    let tag_version = tag.trim().strip_prefix('v').unwrap_or(tag.trim());
    let cargo_version = std::env::var("CARGO_PKG_VERSION")
        .map_err(|err| format!("Failed to read CARGO_PKG_VERSION: {err}"))?;
    if tag_version != cargo_version {
        return Err(format!(
            "git tag 'v{tag_version}' does not match Cargo.toml version '{cargo_version}' — \
             update [workspace.package] version before releasing"
        )
        .into());
    }
    Ok(())
}

fn execute(program: &str, args: &[&str]) -> Result<Output, Box<dyn Error>> {
    Command::new(program)
        .args(args)
        .output()
        .map_err(|err| format!("Failed to execute {program} {}: {err}", args.join(" ")).into())
}

fn parse_stdout(program: &str, output: Output) -> Result<String, Box<dyn Error>> {
    String::from_utf8(output.stdout)
        .map_err(|err| format!("Invalid UTF-8 in {program} output: {err}").into())
}
