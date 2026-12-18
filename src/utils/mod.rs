use std::fs::{self, OpenOptions};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

static LOGGING_INIT: OnceLock<LoggingStatus> = OnceLock::new();

/// Outcome of the one-time logging initialization.
#[derive(Debug, Clone)]
pub struct LoggingStatus {
    pub file_logging_active: bool,
    pub note: Option<String>,
}

/// Initialize structured tracing once for the entire process.
///
/// Uses `RUST_LOG` when set, defaulting to `diskpilot=info,warn`.
/// If optional diagnostic file logging cannot be initialized, console logging
/// remains active and the application continues normally.
pub fn init_logging(log_dir: Option<&Path>, enable_file_logging: bool) -> &'static LoggingStatus {
    LOGGING_INIT.get_or_init(|| {
        let env_filter = EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new("diskpilot=info,warn"));

        let stderr_layer = tracing_subscriber::fmt::layer()
            .with_target(true)
            .with_thread_ids(false)
            .with_writer(std::io::stderr);

        let (file_layer, status) = if enable_file_logging {
            match open_log_file(log_dir) {
                Ok(file) => {
                    let layer = tracing_subscriber::fmt::layer()
                        .with_ansi(false)
                        .with_target(true)
                        .with_writer(Mutex::new(file));
                    (
                        Some(layer),
                        LoggingStatus {
                            file_logging_active: true,
                            note: None,
                        },
                    )
                }
                Err(reason) => (
                    None,
                    LoggingStatus {
                        file_logging_active: false,
                        note: Some(reason),
                    },
                ),
            }
        } else {
            (
                None,
                LoggingStatus {
                    file_logging_active: false,
                    note: Some("file logging disabled by configuration".to_owned()),
                },
            )
        };

        let _ = tracing_subscriber::registry()
            .with(env_filter)
            .with(stderr_layer)
            .with(file_layer)
            .try_init();

        status
    })
}

fn open_log_file(log_dir: Option<&Path>) -> Result<fs::File, String> {
    let dir = log_dir.ok_or_else(|| "OS log directory could not be resolved".to_owned())?;
    fs::create_dir_all(dir).map_err(|err| format!("failed to create log directory: {err}"))?;
    let log_path = dir.join("diskpilot.log");
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|err| format!("failed to open log file: {err}"))
}
