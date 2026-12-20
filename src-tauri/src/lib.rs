mod archive;
mod commands;
mod notify;
mod reminders;
mod state;
mod store;
mod tray;
mod update;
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
        // Zdjęcia dań i ikony idą przez własny protokół: najpierw z dysku (podgląd
        // offline), a gdy pliku nie ma - przez klienta z allowlistą, z zapisem na dysk.
        .register_asynchronous_uri_scheme_protocol("wdimg", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn(async move {
                let image = match app.try_state::<Arc<AppState>>() {
                    Some(state) => state.inner().clone().image(&path).await,
                    None => None,
                };
                let response = match image {
                    Some((bytes, mime)) => tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", mime)
                        .header("Cache-Control", "max-age=604800")
                        .body(bytes),
                    None => tauri::http::Response::builder().status(404).body(Vec::new()),
                };
                if let Ok(r) = response {
                    responder.respond(r);
                }
            });
        })
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let state = Arc::new(AppState::new(store::Files::new(dir)));
            // Wersja z tauri.conf.json - to ją porównujemy z wydaniami na GitHubie.
            state.update.lock().unwrap().current = app.package_info().version.to_string();
            app.manage(state.clone());

            // Domyślnie włącz autostart przy pierwszym uruchomieniu.
            if state.settings().autostart {
                use tauri_plugin_autostart::ManagerExt;
                let _ = app.autolaunch().enable();
            }

            notify::init(app.handle());
            store::forget_github_token();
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
            commands::rate_meal,
            commands::test_notification,
            commands::storage_info,
            commands::update_status,
            commands::check_update,
            commands::install_update,
            commands::set_accept_default,
            commands::simulate_move,
            commands::confirm_move,
            commands::get_settings,
            commands::save_settings,
            commands::credentials_status,
            commands::save_credentials,
            commands::clear_credentials,
            commands::take_pending_navigation,
            commands::get_notices,
            commands::mark_notices_seen,
            commands::dismiss_notice,
        ])
        .build(tauri::generate_context!())
        .expect("błąd uruchamiania aplikacji");

    app.run(|_app, event| {
        // Zamknięcie ostatniego okna nie kończy aplikacji - działa dalej w zasobniku.
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
