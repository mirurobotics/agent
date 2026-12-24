// internal crates
use super::*;

// Hold this under `#[serial(rust_log)]`, since the env var is process-wide.
struct RustLogGuard {
    prior: Option<String>,
}

impl RustLogGuard {
    fn cleared() -> Self {
        let guard = Self::capture();
        // SAFETY: callers must be `#[serial(rust_log)]`.
        unsafe {
            std::env::remove_var("RUST_LOG");
        }
        guard
    }

    fn capture() -> Self {
        Self {
            prior: std::env::var("RUST_LOG").ok(),
        }
    }
}

impl Drop for RustLogGuard {
    fn drop(&mut self) {
        // SAFETY: the surrounding test is `#[serial(rust_log)]`, so no other
        // test mutates `RUST_LOG` concurrently; the only readers are tracing's
        // env-filter constructors invoked synchronously inside the test body.
        unsafe {
            match &self.prior {
                Some(level) => std::env::set_var("RUST_LOG", level),
                None => std::env::remove_var("RUST_LOG"),
            }
        }
    }
}

#[tokio::test]
async fn test_build_layers_stdout_debug() {
    let dir = test_dirs::temp("miru_test_build_layers_stdout").unwrap();
    let options = Options {
        stdout: true,
        log_level: LogLevel::Debug,
        log_dir: dir.path().clone(),
    };
    let log_layers = logs::build_layers(options).unwrap();

    log_layers
        .reload_handle
        .reload(EnvFilter::new("warn"))
        .expect("reload on freshly-built handle should succeed");

    let subscriber = Registry::default().with(log_layers.composite);
    tracing::subscriber::with_default(subscriber, || {
        tracing::warn!("hello from build_layers stdout test");
    });
}

#[tokio::test]
async fn test_build_layers_file_only_warn() {
    let dir = test_dirs::temp("miru_test_build_layers_file").unwrap();
    let options = Options {
        stdout: false,
        log_level: LogLevel::Warn,
        log_dir: dir.path().clone(),
    };
    let log_layers = logs::build_layers(options).unwrap();

    log_layers
        .reload_handle
        .reload(EnvFilter::new("error"))
        .expect("reload on freshly-built handle should succeed");

    let subscriber = Registry::default().with(log_layers.composite);
    tracing::subscriber::with_default(subscriber, || {
        tracing::error!("hello from build_layers file-only test");
    });
}

#[tokio::test]
async fn test_build_layers_open_log_file_err_if_dir_is_file() {
    let dir = test_dirs::temp("miru_test_build_layers_bad_dir").unwrap();
    let log_dir = dir.path().join("not-a-dir");
    std::fs::write(&log_dir, b"").unwrap();
    let options = Options {
        stdout: false,
        log_level: LogLevel::Info,
        log_dir,
    };
    assert!(matches!(
        logs::build_layers(options),
        Err(LogsErr::OpenLogFile(_))
    ));
}

#[tokio::test]
#[serial(rust_log)]
async fn test_build_layers_respects_rust_log_when_set() {
    let _guard = RustLogGuard::capture();
    // SAFETY: `#[serial(rust_log)]` excludes other rust_log-touching tests;
    // the guard restores prior state on drop so we don't leak `info` to the
    // next serialized test.
    unsafe {
        std::env::set_var("RUST_LOG", "info");
    }

    let dir = test_dirs::temp("miru_test_build_layers_rustlog_set").unwrap();
    let options = Options {
        stdout: false,
        log_level: LogLevel::Debug,
        log_dir: dir.path().clone(),
    };
    let log_layers = logs::build_layers(options).unwrap();
    assert!(
        log_layers.env_filter_locked,
        "build_layers should report env_filter_locked=true when RUST_LOG is set"
    );
}

#[tokio::test]
#[serial(rust_log)]
async fn test_build_layers_uses_options_when_rust_log_unset() {
    let _guard = RustLogGuard::cleared();

    let dir = test_dirs::temp("miru_test_build_layers_rustlog_unset").unwrap();
    let options = Options {
        stdout: false,
        log_level: LogLevel::Debug,
        log_dir: dir.path().clone(),
    };
    let log_layers = logs::build_layers(options).unwrap();
    assert!(
        !log_layers.env_filter_locked,
        "build_layers should report env_filter_locked=false when RUST_LOG is unset"
    );
}

#[tokio::test]
#[serial(rust_log)]
async fn test_build_layers_reload_handle_changes_filter() {
    let _guard = RustLogGuard::cleared();

    let dir = test_dirs::temp("miru_test_build_layers_reload").unwrap();
    let options = Options {
        stdout: true,
        log_level: LogLevel::Warn,
        log_dir: dir.path().clone(),
    };
    let log_layers = logs::build_layers(options).unwrap();
    assert!(
        !log_layers.env_filter_locked,
        "RUST_LOG was cleared, env filter should not be locked"
    );

    let buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let subscriber = Registry::default()
        .with(log_layers.composite)
        .with(fmt::layer().with_writer(CapturingWriter(buf.clone())));

    tracing::subscriber::with_default(subscriber, || {
        tracing::debug!("before-reload");
        log_layers
            .reload_handle
            .reload(EnvFilter::new("debug"))
            .expect("reload should succeed on a non-locked filter");
        tracing::debug!("after-reload");
    });

    let captured = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
    assert!(
        !captured.contains("before-reload"),
        "pre-reload debug event should be filtered out: {captured}"
    );
    assert!(
        captured.contains("after-reload"),
        "post-reload debug event should be emitted: {captured}"
    );
}
