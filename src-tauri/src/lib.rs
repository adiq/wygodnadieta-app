mod commands;
mod notify;
mod reminders;
mod state;
mod store;
mod tray;
mod window;

use state::AppState;
use std::sync::Arc;
use tauri::Manager;

/// Argument, z którym autostart uruchamia aplikację (bez okna, tylko zasobnik).
pub const HIDDEN_ARG: &str = "--hidden";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // Druga kopia aplikacji → pokaż okno pierwszej.
            window::show(app);
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .max_file_size(512 * 1024)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN_ARG]),
        ));
    #[cfg(not(windows))]
    {
        builder = builder.plugin(tauri_plugin_notification::init());
    }

    let app = builder
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let state = Arc::new(AppState::new(store::Files::new(dir)));
            app.manage(state.clone());

            // Domyślnie włącz autostart przy pierwszym uruchomieniu.
            if state.settings().autostart {
                use tauri_plugin_autostart::ManagerExt;
                let _ = app.autolaunch().enable();
            }

            tray::init(app.handle())?;
            let hidden = std::env::args().any(|a| a == HIDDEN_ARG);
            if !hidden {
                window::show(app.handle());
            }
            reminders::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_overview,
            commands::refresh,
            commands::get_day_menu,
            commands::choose_meal,
            commands::set_accept_default,
            commands::simulate_move,
            commands::confirm_move,
            commands::get_settings,
            commands::save_settings,
            commands::credentials_status,
            commands::save_credentials,
            commands::clear_credentials,
            commands::take_pending_navigation,
        ])
        .build(tauri::generate_context!())
        .expect("błąd uruchamiania aplikacji");

    app.run(|_app, event| {
        // Zamknięcie ostatniego okna nie kończy aplikacji — działa dalej w zasobniku.
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
