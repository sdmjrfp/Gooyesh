#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    sync::{atomic::{AtomicU64, Ordering}, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use gooyesh_core::{
    database::{Database, JobRecord, NewJob},
    AudioSource, EngineSelection,
};
use gooyesh_platform::{CredentialStore, NativeCredentialStore};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

static JOB_SEQUENCE: AtomicU64 = AtomicU64::new(1);
const GEMINI_KEY_NAME: &str = "gemini-api-key";

struct AppState {
    database: Mutex<Database>,
    credentials: NativeCredentialStore,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct JobView {
    id: String,
    source: String,
    engine: String,
    state: String,
    created_at_ms: i64,
    updated_at_ms: i64,
    source_name: Option<String>,
    output_path: Option<String>,
    model_fingerprint: Option<String>,
    error_message: Option<String>,
}

impl From<JobRecord> for JobView {
    fn from(job: JobRecord) -> Self {
        Self {
            id: job.id,
            source: job.source,
            engine: job.engine,
            state: job.state,
            created_at_ms: job.created_at_ms,
            updated_at_ms: job.updated_at_ms,
            source_name: job.source_name,
            output_path: job.output_path,
            model_fingerprint: job.model_fingerprint,
            error_message: job.error_message,
        }
    }
}

fn now_ms() -> Result<i64, String> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    i64::try_from(elapsed.as_millis()).map_err(|error| error.to_string())
}

#[tauri::command]
fn create_job(
    state: State<'_, AppState>,
    source: AudioSource,
    source_name: Option<String>,
) -> Result<JobView, String> {
    let engine = EngineSelection::default_for(source).engine;
    let created_at_ms = now_ms()?;
    let id = format!(
        "job-{created_at_ms}-{}",
        JOB_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let database = state.database.lock().map_err(|error| error.to_string())?;
    database
        .create_job(NewJob {
            id: &id,
            source,
            engine,
            created_at_ms,
            source_name: source_name.as_deref(),
            output_path: None,
            model_fingerprint: None,
        })
        .map_err(|error| error.to_string())?;
    database
        .get_job(&id)
        .map_err(|error| error.to_string())?
        .map(JobView::from)
        .ok_or_else(|| "job was created but could not be read back".to_string())
}

#[tauri::command]
fn list_jobs(state: State<'_, AppState>, limit: Option<usize>) -> Result<Vec<JobView>, String> {
    let database = state.database.lock().map_err(|error| error.to_string())?;
    database
        .list_jobs(limit.unwrap_or(50).clamp(1, 100))
        .map(|jobs| jobs.into_iter().map(JobView::from).collect())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_job(state: State<'_, AppState>, id: String) -> Result<Option<JobView>, String> {
    let database = state.database.lock().map_err(|error| error.to_string())?;
    database
        .get_job(&id)
        .map(|job| job.map(JobView::from))
        .map_err(|error| error.to_string())
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PreferenceKey {
    IdleUnloadSeconds,
    WorkerThreads,
    UpdateMode,
}

impl PreferenceKey {
    fn as_str(self) -> &'static str {
        match self {
            Self::IdleUnloadSeconds => "idle_unload_seconds",
            Self::WorkerThreads => "worker_threads",
            Self::UpdateMode => "update_mode",
        }
    }

    fn validate(self, value: &str) -> Result<(), String> {
        match self {
            Self::IdleUnloadSeconds => {
                let seconds = value.parse::<u64>().map_err(|error| error.to_string())?;
                if seconds > 3600 {
                    return Err("idle unload must be between 0 and 3600 seconds".into());
                }
            }
            Self::WorkerThreads => {
                let threads = value.parse::<usize>().map_err(|error| error.to_string())?;
                if !(1..=16).contains(&threads) {
                    return Err("worker threads must be between 1 and 16".into());
                }
            }
            Self::UpdateMode if !matches!(value, "automatic" | "notify" | "off") => {
                return Err("update mode must be automatic, notify, or off".into());
            }
            Self::UpdateMode => {}
        }
        Ok(())
    }
}

#[tauri::command]
fn get_preference(
    state: State<'_, AppState>,
    key: PreferenceKey,
) -> Result<Option<String>, String> {
    let database = state.database.lock().map_err(|error| error.to_string())?;
    database
        .get_preference(key.as_str())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn set_preference(
    state: State<'_, AppState>,
    key: PreferenceKey,
    value: String,
) -> Result<(), String> {
    key.validate(&value)?;
    let database = state.database.lock().map_err(|error| error.to_string())?;
    database
        .set_preference(key.as_str(), &value, now_ms()?)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn has_gemini_api_key(state: State<'_, AppState>) -> Result<bool, String> {
    state
        .credentials
        .read_secret(GEMINI_KEY_NAME)
        .map(|secret| secret.is_some())
        .map_err(|_| "secure credential store is unavailable".to_string())
}

#[tauri::command]
fn save_gemini_api_key(
    state: State<'_, AppState>,
    api_key: String,
) -> Result<(), String> {
    let api_key = api_key.trim();
    if api_key.is_empty() || api_key.len() > 1024 {
        return Err("کلید API خالی یا بیش از حد بلند است.".into());
    }
    state
        .credentials
        .save_secret(GEMINI_KEY_NAME, api_key)
        .map_err(|_| "ذخیره در مخزن امن سیستم‌عامل ناموفق بود.".to_string())
}

#[tauri::command]
fn clear_gemini_api_key(state: State<'_, AppState>) -> Result<(), String> {
    state
        .credentials
        .delete_secret(GEMINI_KEY_NAME)
        .map_err(|_| "حذف از مخزن امن سیستم‌عامل ناموفق بود.".to_string())
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&app_data_dir)?;
            let database = Database::open(app_data_dir.join("gooyesh.sqlite3"))?;
            app.manage(AppState {
                database: Mutex::new(database),
                credentials: NativeCredentialStore::new(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            create_job,
            list_jobs,
            get_job,
            get_preference,
            set_preference,
            has_gemini_api_key,
            save_gemini_api_key,
            clear_gemini_api_key
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Gooyesh desktop shell");
}
