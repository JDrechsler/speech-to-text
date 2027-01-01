mod audio;
#[cfg(test)]
mod benchmark;
#[cfg(target_os = "macos")]
mod audio_devices;
mod cloud;
mod commands;
mod dictionary;
mod engines;
mod frontmost;
mod history;
mod local;
mod local_server;
mod login_item;
mod media;
mod microphone;
mod models;
mod paste;
mod paths;
mod profiles;
mod rewrite;
mod secrets;
mod session;
mod settings;
mod state;
mod tray;
mod windows;

use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutEvent, ShortcutState};

const CLEANUP_INTERVAL: Duration = Duration::from_secs(60 * 60);

fn toggle_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::ALT), Code::Space)
}

fn cancel_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::ALT), Code::Escape)
}

fn on_shortcut(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    if *shortcut == toggle_shortcut() {
        session::toggle(app);
    } else if *shortcut == cancel_shortcut() {
        session::cancel(app);
    }
}

fn on_command_line(app: &AppHandle, args: &[String]) {
    if args.iter().any(|arg| arg == "--toggle") {
        session::toggle(app);
    } else if args.iter().any(|arg| arg == "--cancel") {
        session::cancel(app);
    } else if args.iter().any(|arg| arg == "--history") {
        windows::open_history(app);
    } else {
        windows::open_settings(app);
    }
}

fn register_shortcuts(app: &AppHandle) {
    let shortcut = toggle_shortcut();
    if let Err(error) = app.global_shortcut().register(shortcut) {
        eprintln!("could not register {shortcut:?}: {error}");
    }
}

pub(crate) fn sync_cancel_shortcut(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let recording = state::shared(&handle).phase() == state::Phase::Recording;
        let shortcuts = handle.global_shortcut();
        let cancel = cancel_shortcut();
        if recording && !shortcuts.is_registered(cancel) {
            if let Err(error) = shortcuts.register(cancel) {
                eprintln!("could not register {cancel:?}: {error}");
            }
        } else if !recording && shortcuts.is_registered(cancel) {
            let _ = shortcuts.unregister(cancel);
        }
    });
}

fn start_hourly_cleanup() {
    tauri::async_runtime::spawn(async {
        loop {
            tokio::time::sleep(CLEANUP_INTERVAL).await;
            history::cleanup_expired();
        }
    });
}

fn finish_launch(app: &AppHandle) {
    let state = state::shared(app);
    if !state.settings().keychain_imported {
        import_mac_app_keys();
        state.update_settings(|settings| settings.keychain_imported = true);
        tray::refresh(app);
    }
    if state::engine_setup_hint(state.settings().engine, &state).is_some() {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || windows::open_settings(&handle));
    }
}

#[cfg(target_os = "macos")]
fn import_mac_app_keys() {
    let secret_fields: Vec<_> = engines::all_credential_fields().filter(|field| field.is_secret).collect();
    secrets::copy_from_mac_app_keychain(secret_fields.iter().map(|field| field.id));
}

#[cfg(not(target_os = "macos"))]
fn import_mac_app_keys() {}

pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| on_command_line(app, &args)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(on_shortcut).build());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_autostart::Builder::new().build());
    let app = builder
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            dictionary::ensure_file_exists();
            history::cleanup_expired();
            let app_state = state::AppState::new(media::Media::new(app.path().resource_dir().ok()));
            engines::export_manifest(app_state.local_model());
            local_server::start(app_state.clone());
            app.manage(app_state);
            tray::create(app.handle())?;
            windows::create_overlay(app.handle())?;
            register_shortcuts(app.handle());
            start_hourly_cleanup();
            let handle = app.handle().clone();
            std::thread::spawn(move || finish_launch(&handle));
            Ok(())
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("error while building Speech to Text");

    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        RunEvent::Exit => state::shared(app).local.unload(),
        _ => {}
    });
}
