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
            library::servers::smb_discover,
            library::servers::smb_connect,
            library::servers::smb_add_shares,
            library::migrate::migrate_setup,
            library::migrate::migrate_pick_destination,
            library::migrate::migrate_set_sources,
            library::migrate::migrate_start,
            library::migrate::migrate_stop,
            library::migrate::migrate_pause,
            library::migrate::migrate_view,
            library::migrate::migrate_choose,
            library::migrate::migrate_keep,
            library::migrate::migrate_reveal,
        ])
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