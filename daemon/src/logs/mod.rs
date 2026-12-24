// standard crates
use std::path::PathBuf;

// internal crates
use crate::models::status::impl_status_enum;
use crate::platform;

// external crates
use serde::Serialize;
use thiserror::Error;
#[allow(unused_imports)]
use tracing::{debug, error, info, trace, warn};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::{fmt, prelude::*, registry::Registry, reload, EnvFilter};

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Trace,
    Debug,
    #[default]
    Info,
    Warn,
    Error,
}

impl_status_enum!(
    enum LogLevel,
    default: Info,
    label: "log level",
    log: error,
    display: true,
    case_insensitive: true,
    on_non_string: default,
    aliases: [ "warning" => Warn ],
    mappings: [
        Trace => "trace",
        Debug => "debug",
        Info => "info",
        Warn => "warn",
        Error => "error",
    ]
);

pub struct Options {
    pub stdout: bool,
    pub log_level: LogLevel,
    pub log_dir: PathBuf,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            stdout: true,
            log_level: LogLevel::Info,
            log_dir: platform::log_dir(),
        }
    }
}

#[derive(Debug, Error)]
pub enum LogsErr {
    #[error("failed to install global tracing subscriber: {0}")]
    SetGlobalDefault(#[from] tracing::subscriber::SetGlobalDefaultError),
    #[error("failed to reload tracing filter: {0}")]
    ReloadFailed(String),
    #[error("failed to open log file: {0}")]
    OpenLogFile(#[from] tracing_appender::rolling::InitError),
}

impl crate::errors::Error for LogsErr {}

type ReloadHandle = reload::Handle<EnvFilter, Registry>;

pub type BoxedLogLayer = Box<dyn tracing_subscriber::Layer<Registry> + Send + Sync + 'static>;

pub struct LoggingGuard {
    _worker: WorkerGuard,
    reload_handle: ReloadHandle,
    // True if RUST_LOG provided the initial filter; reload_level becomes a no-op.
    env_filter_locked: bool,
}

impl LoggingGuard {
    /// A no-op if `RUST_LOG` was set at process startup: the env filter wins.
    pub fn reload_level(&self, level: LogLevel) -> Result<(), LogsErr> {
        if self.env_filter_locked {
            return Ok(());
        }
        let new_filter = EnvFilter::new(level.to_string());
        self.reload_handle
            .reload(new_filter)
            .map_err(|err| LogsErr::ReloadFailed(err.to_string()))?;
        Ok(())
    }

    pub fn env_filter_locked(&self) -> bool {
        self.env_filter_locked
    }
}

pub fn init(options: Options) -> Result<LoggingGuard, LogsErr> {
    let log_layers = build_layers(options)?;
    let subscriber = Registry::default().with(log_layers.composite);
    tracing::subscriber::set_global_default(subscriber)?;
    Ok(LoggingGuard {
        _worker: log_layers.worker_guard,
        reload_handle: log_layers.reload_handle,
        env_filter_locked: log_layers.env_filter_locked,
    })
}

pub struct LogLayers {
    pub composite: BoxedLogLayer,
    pub worker_guard: WorkerGuard,
    pub reload_handle: ReloadHandle,
    pub env_filter_locked: bool,
}

pub fn build_layers(options: Options) -> Result<LogLayers, LogsErr> {
    let file_appender = RollingFileAppender::builder()
        .rotation(Rotation::HOURLY)
        .filename_prefix("miru.log")
        .build(options.log_dir)?;
    let (non_blocking, worker_guard) = tracing_appender::non_blocking(file_appender);

    let (env_filter, env_filter_locked) = match EnvFilter::try_from_default_env() {
        Ok(env_filter) => (env_filter, true),
        Err(_) => (EnvFilter::new(options.log_level.to_string()), false),
    };

    let (reload_layer, reload_handle) = reload::Layer::new(env_filter);

    let composite: BoxedLogLayer = if options.stdout {
        let fmt_layer = fmt::layer()
            .with_file(true)
            .with_line_number(true)
            .with_thread_ids(true)
            .with_thread_names(true);
        reload_layer.and_then(fmt_layer).boxed()
    } else {
        let fmt_layer = fmt::layer()
            .with_writer(non_blocking)
            .with_file(true)
            .with_ansi(false)
            .with_line_number(true)
            .with_thread_ids(true)
            .with_thread_names(true);
        reload_layer.and_then(fmt_layer).boxed()
    };

    Ok(LogLayers {
        composite,
        worker_guard,
        reload_handle,
        env_filter_locked,
    })
}
