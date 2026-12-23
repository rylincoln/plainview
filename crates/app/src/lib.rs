//! The desktop app's own side: what the window can ask for. The work itself
//! is done by the core library.

mod commands;
pub mod models;
pub mod session;
pub mod store;
pub mod update;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(commands::setup)
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
