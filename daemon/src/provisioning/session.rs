// internal crates
use crate::disk::settings;
use crate::filesys::{self, dirs, path::PathExt};
use crate::http;
use crate::logs;
use crate::provisioning::{display, errors::*, shared};
use crate::shutdown::RunOutcome;
use backend_api::models as backend_client;

pub(super) struct Session {
    pub settings: settings::Settings,
    pub http_client: http::Client,
    pub token: String,
    command: &'static str,
    log_dir: filesys::Dir,
    log_guard: logs::LoggingGuard,
}

impl Session {
    pub async fn start(
        command: &'static str,
        determine_settings: impl FnOnce() -> settings::Settings,
    ) -> Result<Self, ProvisionErr> {
        let log_dir = dirs::create_temp(&format!("miru-agent-{command}-logs")).await?;
        let session = Self::start_in(log_dir.clone(), command, determine_settings);
        if session.is_err() {
            delete_log_dir(command, &log_dir).await;
        }
        session
    }

    fn start_in(
        log_dir: filesys::Dir,
        command: &'static str,
        determine_settings: impl FnOnce() -> settings::Settings,
    ) -> Result<Self, ProvisionErr> {
        let options = logs::Options {
            // lint:allow(funccomment) — stdout carries the command's output
            stdout: false,
            log_dir: log_dir.path().to_path_buf(),
            ..Default::default()
        };
        let log_guard = logs::init(options)?;

        let settings = determine_settings();
        let http_client = http::Client::new(&settings.backend.host.as_url())?;
        let token = shared::read_token_from_env()?;

        Ok(Self {
            settings,
            http_client,
            token,
            command,
            log_dir,
            log_guard,
        })
    }

    pub async fn finish(self) {
        drop(self.log_guard);
        delete_log_dir(self.command, &self.log_dir).await;
    }
}

async fn delete_log_dir(command: &str, log_dir: &filesys::Dir) {
    if let Err(err) = dirs::delete(log_dir).await {
        eprintln!("failed to clean up {command} log dir: {err}");
    }
}

pub(super) fn report(
    command: &str,
    result: Result<backend_client::Device, ProvisionErr>,
) -> RunOutcome {
    match result {
        Ok(device) => {
            println!("{}", success_message(command, &device.name));
            RunOutcome::Completed
        }
        Err(err) => {
            println!("{}", failure_message(command, &err));
            RunOutcome::Failed
        }
    }
}

fn success_message(command: &str, device_name: &str) -> String {
    let device_name = display::color(device_name, display::Colors::Green);
    display::format_info(&format!(
        "Successfully {command}ed this device as {device_name}!"
    ))
}

fn failure_message(command: &str, err: &ProvisionErr) -> String {
    format!("An error occurred during {command}ing.\n\nError: {err}\n")
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
