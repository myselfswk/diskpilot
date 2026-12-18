use diskpilot::app::DiskPilotApp;
use diskpilot::config::{ConfigLoadOutcome, load_config};
use diskpilot::core::state::AppState;
use diskpilot::db::Database;
use diskpilot::db::repositories::{scans as scans_repo, settings as settings_repo};
use diskpilot::domain::settings::ApplicationSettings;
use diskpilot::platform::PlatformInfo;
use diskpilot::utils::init_logging;

fn main() -> eframe::Result<()> {
    let platform = PlatformInfo::detect();
    let config_path = platform.paths.as_ref().map(|p| p.config_file());
    let db_path = platform.paths.as_ref().map(|p| p.database_file());
    let log_dir = platform.paths.as_ref().map(|p| p.log_dir.clone());

    let outcome = match config_path.as_deref() {
        Some(path) => load_config(path),
        None => ConfigLoadOutcome::NotFoundUseDefaults(Default::default()),
    };

    let enable_file_logging = match &outcome {
        ConfigLoadOutcome::Loaded(cfg) | ConfigLoadOutcome::NotFoundUseDefaults(cfg) => {
            cfg.enable_file_logging
        }
        ConfigLoadOutcome::LoadFailed {
            fallback_in_memory, ..
        } => fallback_in_memory.enable_file_logging,
    };

    let log_status = init_logging(log_dir.as_deref(), enable_file_logging);

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = platform.kind.display_name(),
        arch = platform.arch,
        file_logging = log_status.file_logging_active,
        "Starting DiskPilot"
    );

    if let Some(note) = &log_status.note {
        tracing::warn!(reason = %note, "Diagnostic file logging inactive");
    }

    if let ConfigLoadOutcome::LoadFailed { ref error, .. } = outcome {
        tracing::error!(error = %error, "Configuration failed to load; preserving existing file");
    }

    let (db_result, persisted_settings, recent_scans) = match db_path.as_deref() {
        Some(path) => match Database::open(path) {
            Ok(db) => {
                let schema_ver = db.schema_version().unwrap_or(0);
                tracing::info!(schema_version = schema_ver, "Local SQLite database ready");

                let loaded_settings = match settings_repo::load(&db) {
                    Ok(Some(s)) => Some(s),
                    Ok(None) => {
                        let defaults = ApplicationSettings::default();
                        if let Err(err) = settings_repo::save(&db, &defaults) {
                            tracing::warn!(error = %err, "Failed to persist initial SQLite settings");
                        }
                        Some(defaults)
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed to load SQLite settings; using defaults");
                        None
                    }
                };

                let recent = scans_repo::list_recent(&db, 10).unwrap_or_default();
                (Ok(db), loaded_settings, recent)
            }
            Err(err) => {
                tracing::error!(error = %err, "Database initialization failed; continuing without persistence");
                (Err(err.to_string()), None, Vec::new())
            }
        },
        None => (
            Err("OS application data directory could not be resolved".to_owned()),
            None,
            Vec::new(),
        ),
    };

    let state = AppState::new(
        platform,
        config_path,
        outcome,
        db_path,
        db_result,
        persisted_settings,
        recent_scans,
    );

    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("DiskPilot")
            .with_inner_size([1040.0, 680.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "DiskPilot",
        native_options,
        Box::new(|_cc| Ok(Box::new(DiskPilotApp::new(state)))),
    )
}
