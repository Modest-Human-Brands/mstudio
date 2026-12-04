mod library;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }

    library::register(builder)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![
            library::library_snapshot,
            library::library_locations,
            library::library_pick_folder,
            library::library_scan,
            library::library_set_paused,
            library::library_rescan,
            library::library_check_sources,
            library::library_remove_source,
            library::library_thumbnail,
            library::library_open,
            library::library_close,
            library::library_reveal,
            library::library_open_outside,
            library::connections::connections_view,
            library::connections::connections_test,
            library::connections::connections_cancel,
            library::servers::smb_discover,
            library::servers::smb_connect,
            library::servers::smb_add_shares,
            library::migrate::migrate_setup,
            library::migrate::migrate_set_destination,
            library::migrate::migrate_set_sources,
            library::migrate::migrate_start,
            library::migrate::migrate_stop,
            library::migrate::migrate_pause,
            library::migrate::migrate_view,
            library::migrate::migrate_choose,
            library::migrate::migrate_keep,
            library::migrate::migrate_reveal,
            library::migrate::duplicates_keep,
            library::migrate::removal::removal_preview,
            library::migrate::removal::removal_start,
            library::migrate::removal::removal_retry,
            library::migrate::removal::removal_pause,
            library::migrate::removal::removal_stop,
            library::migrate::removal::removal_close,
            library::migrate::removal::removal_view,
            library::migrate::removal::removal_resume,
            library::migrate::removal::removal_end,
            library::migrate::removal::removal_quit,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && library::migrate::removal::holds_the_window(tauri::Manager::app_handle(window))
            {
                api.prevent_close();
            }
        })
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            library::setup(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}