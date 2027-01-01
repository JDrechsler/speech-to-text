mod history;
mod rewrite;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::audio::{self, InputDevice};
use crate::dictionary;
use crate::engines::{self, Engine, EngineInfo};
use crate::login_item;
use crate::models::{self, LocalModel};
use crate::paste;
use crate::paths;
use crate::secrets;
use crate::settings::Settings;
use crate::state::{self, OverlayState};
use crate::windows;

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        overlay_state,
        get_settings,
        engine_catalog,
        engine_status,
        set_engine,
        use_cloud,
        set_local_language,
        set_stepfun_language,
        set_spoken_languages,
        set_microphone,
        set_pause_media,
        local_models,
        local_languages,
        spoken_language_catalog,
        select_local_model,
        download_local_model,
        cancel_local_download,
        delete_local_model,
        saved_credentials,
        save_credential,
        remove_credential,
        input_devices,
        general_status,
        set_launch_at_login,
        request_accessibility,
        open_dictionary,
        open_recordings,
        open_url,
        history::history_entries,
        history::delete_history_entry,
        history::recording_audio,
        history::reveal_recording,
        history::retranscribe,
        copy_text,
        open_history_window,
        rewrite::rewrite_catalog,
        rewrite::profile_settings,
        rewrite::save_profile_settings,
        rewrite::rewrite_targets,
        rewrite::add_rewrite_model,
        rewrite::remove_rewrite_model,
        rewrite::list_model_names,
        rewrite::running_apps,
        rewrite::app_identity_of_file,
        rewrite::add_app_profile,
        rewrite::remove_app_profile,
    ]
}

#[tauri::command]
fn overlay_state(app: AppHandle) -> OverlayState {
    state::shared(&app).overlay_state()
}

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    state::shared(&app).settings()
}

#[tauri::command]
fn engine_catalog() -> Vec<EngineInfo> {
    Engine::ALL.into_iter().map(Engine::info).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EngineStatus {
    id: Engine,
    setup_hint: Option<String>,
}

#[tauri::command]
fn engine_status(app: AppHandle) -> Vec<EngineStatus> {
    let state = state::shared(&app);
    Engine::ALL
        .into_iter()
        .map(|id| EngineStatus { id, setup_hint: state::engine_setup_hint(id, &state) })
        .collect()
}

#[tauri::command]
fn set_engine(app: AppHandle, engine: Engine) -> Settings {
    state::choose_engine(&state::shared(&app), engine)
}

#[tauri::command]
fn use_cloud(app: AppHandle, cloud: bool) -> Settings {
    let engine = if cloud { state::shared(&app).settings().preferred_cloud() } else { Engine::Local };
    set_engine(app, engine)
}

#[tauri::command]
fn set_local_language(app: AppHandle, language: String) -> Settings {
    state::shared(&app).update_settings(|settings| settings.local_language = language)
}

#[tauri::command]
fn set_stepfun_language(app: AppHandle, language: String) -> Settings {
    state::shared(&app).update_settings(|settings| settings.stepfun_language = language)
}

#[tauri::command]
fn set_spoken_languages(app: AppHandle, languages: Vec<String>) -> Settings {
    let languages = models::spoken_languages(&languages);
    state::shared(&app).update_settings(|settings| settings.spoken_languages = languages)
}

#[tauri::command]
fn set_microphone(app: AppHandle, microphone: Option<String>) -> Settings {
    state::shared(&app).update_settings(|settings| settings.microphone = microphone)
}

#[tauri::command]
fn set_pause_media(app: AppHandle, enabled: bool) -> Settings {
    state::shared(&app).update_settings(|settings| settings.pause_media = enabled)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelStatus {
    #[serde(flatten)]
    model: LocalModel,
    is_installed: bool,
    is_selected: bool,
    is_downloading: bool,
}

#[tauri::command]
fn local_models(app: AppHandle) -> Vec<ModelStatus> {
    let state = state::shared(&app);
    let selected = state.local_model().id;
    models::CATALOG
        .iter()
        .map(|model| ModelStatus {
            model: *model,
            is_installed: model.is_installed(),
            is_selected: model.id == selected,
            is_downloading: state.downloads.is_running(model),
        })
        .collect()
}

#[derive(Serialize)]
struct Language {
    code: &'static str,
    name: &'static str,
}

#[tauri::command]
fn local_languages() -> Vec<Language> {
    models::LANGUAGES.iter().map(|&(code, name)| Language { code, name }).collect()
}

#[tauri::command]
fn spoken_language_catalog() -> Vec<Language> {
    models::SPOKEN_LANGUAGES.iter().map(|&(code, name)| Language { code, name }).collect()
}

#[tauri::command]
fn select_local_model(app: AppHandle, id: String) -> Result<Settings, String> {
    let model = models::find(&id).ok_or("Unknown model")?;
    let state = state::shared(&app);
    let updated = state.update_settings(|settings| {
        settings.local_model = Some(id);
        settings.engine = Engine::Local;
    });
    engines::export_manifest(model);
    let unload_state = state.clone();
    std::thread::spawn(move || unload_state.local.unload());
    Ok(updated)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    id: &'static str,
    fraction: f64,
    done: bool,
    error: Option<String>,
}

#[tauri::command]
async fn download_local_model(app: AppHandle, id: String) -> Result<(), String> {
    let model = models::find(&id).ok_or("Unknown model")?;
    let state = state::shared(&app);
    let emitter = app.clone();
    let mut last_percent = -1i64;
    let result = state
        .downloads
        .download(model, move |fraction| {
            let percent = (fraction * 100.0) as i64;
            if percent != last_percent {
                last_percent = percent;
                let _ = emitter.emit(
                    "model-download",
                    DownloadProgress { id: model.id, fraction, done: false, error: None },
                );
            }
        })
        .await;
    if result.is_ok() {
        engines::export_manifest(state.local_model());
    }
    let _ = app.emit(
        "model-download",
        DownloadProgress { id: model.id, fraction: 1.0, done: true, error: result.clone().err() },
    );
    result
}

#[tauri::command]
fn cancel_local_download(app: AppHandle, id: String) {
    if let Some(model) = models::find(&id) {
        state::shared(&app).downloads.cancel(model);
    }
}

#[tauri::command]
async fn delete_local_model(app: AppHandle, id: String) -> Result<(), String> {
    let model = models::find(&id).ok_or("Unknown model")?;
    let state = state::shared(&app);
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        if state.local_model().id == model.id {
            state.local.unload();
        }
        let deleted = models::delete(model);
        engines::export_manifest(state.local_model());
        deleted
    })
    .await
    .map_err(|error| error.to_string())?;
    outcome
}

#[tauri::command]
fn saved_credentials(app: AppHandle) -> Vec<String> {
    let settings = state::shared(&app).settings();
    engines::all_credential_fields()
        .filter(|field| state::credential_value(field, &settings).is_some())
        .map(|field| field.id.to_string())
        .collect()
}

#[tauri::command]
fn save_credential(app: AppHandle, id: String, value: String) -> Result<(), String> {
    let value = value.trim().to_string();
    if value.is_empty() {
        return Err("Nothing to save".into());
    }
    if id == "AZURE_SPEECH_ENDPOINT" {
        state::shared(&app).update_settings(|settings| settings.azure_endpoint = Some(value));
        return Ok(());
    }
    secrets::save(&id, &value)
}

#[tauri::command]
fn remove_credential(app: AppHandle, id: String) -> Result<(), String> {
    if id == "AZURE_SPEECH_ENDPOINT" {
        state::shared(&app).update_settings(|settings| settings.azure_endpoint = None);
        return Ok(());
    }
    secrets::delete(&id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Microphones {
    devices: Vec<InputDevice>,
    system_default: Option<String>,
}

#[tauri::command]
fn input_devices() -> Microphones {
    Microphones { devices: audio::input_devices(), system_default: audio::default_device_name() }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeneralStatus {
    version: String,
    platform: &'static str,
    dictionary_terms: usize,
    accessibility_allowed: bool,
    launch_at_login: bool,
}

#[tauri::command]
fn general_status(app: AppHandle) -> GeneralStatus {
    GeneralStatus {
        version: app.package_info().version.to_string(),
        platform: std::env::consts::OS,
        dictionary_terms: dictionary::terms().len(),
        accessibility_allowed: paste::accessibility::is_trusted(false),
        launch_at_login: login_item::is_enabled(&app),
    }
}

#[tauri::command]
fn set_launch_at_login(app: AppHandle, enabled: bool) -> Result<(), String> {
    login_item::set_enabled(&app, enabled)
}

#[tauri::command]
fn request_accessibility() -> bool {
    paste::accessibility::is_trusted(true)
}

#[tauri::command]
fn open_dictionary(app: AppHandle) -> Result<(), String> {
    dictionary::ensure_file_exists();
    app.opener()
        .open_path(paths::dictionary_file().to_string_lossy(), None::<&str>)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn open_recordings(app: AppHandle) -> Result<(), String> {
    app.opener()
        .open_path(paths::recordings_dir().to_string_lossy(), None::<&str>)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    app.opener().open_url(url, None::<&str>).map_err(|error| error.to_string())
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    paste::copy(&text)
}

#[tauri::command]
fn open_history_window(app: AppHandle) {
    windows::open_history(&app);
}
