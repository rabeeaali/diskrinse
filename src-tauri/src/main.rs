//! DiskRinse: the window, and the bridge between it and `diskrinse-core`.

mod commands;
mod state;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(state::AppState::new(data_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::overview,
            commands::cancel_scan,
            commands::scan_junk,
            commands::clean_junk,
            commands::list_simulators,
            commands::delete_simulators,
            commands::scan_projects,
            commands::clean_projects,
            commands::scan_large,
            commands::scan_duplicates,
            commands::trash_paths,
            commands::scan_tree,
            commands::tree_view,
            commands::tree_trash,
            commands::list_apps,
            commands::app_icon,
            commands::app_running,
            commands::app_leftovers,
            commands::uninstall_app,
            commands::reveal,
            commands::open_privacy_settings,
        ])
        .run(tauri::generate_context!())
        .expect("DiskRinse failed to start");
}
