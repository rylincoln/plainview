//! The commands the window can call. Each one hands over to [`Session`]; the
//! only work done here is letting the window load the open case's videos.

use std::path::PathBuf;

use tauri::ipc::Invoke;
use tauri::{App, AppHandle, Emitter, Manager, State};

use crate::session::{CaseView, ClockReading, ImportEvent, RecentView, Res, Session};
use crate::store::{Settings, Store};

/// The event that carries an [`ImportEvent`] to the window.
const IMPORT_EVENT: &str = "import";

pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    let session = Session::new(Store::new(dir));
    // A case folder given on the command line is opened straight away. If it
    // cannot be, the app starts on its list of cases as usual.
    if let Some(case_dir) = std::env::args_os().nth(1) {
        let _ = session.open(&PathBuf::from(case_dir));
    }
    app.manage(session);
    Ok(())
}

pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        recent_cases,
        forget_recent,
        create_case,
        open_case,
        close_case,
        current_case,
        add_videos,
        resume_import,
        cancel_import,
        remove_video,
        set_manual_offset,
        set_wall_clock,
        relocate_video,
        settings,
        set_ffmpeg_dir,
    ]
}

/// Lets the window load the videos of `view`, and nothing else on disk. The
/// web view has no way to take this back, so it lasts until the app quits.
fn allow(app: &AppHandle, view: CaseView) -> Res<CaseView> {
    let scope = app.asset_protocol_scope();
    for file in view.files.values() {
        scope
            .allow_file(&file.play_path)
            .map_err(|e| e.to_string())?;
    }
    Ok(view)
}

#[tauri::command(async)]
fn recent_cases(session: State<Session>) -> Vec<RecentView> {
    session.recent()
}

#[tauri::command(async)]
fn forget_recent(session: State<Session>, dir: PathBuf) -> Res<Vec<RecentView>> {
    session.forget_recent(&dir)
}

#[tauri::command(async)]
fn create_case(
    app: AppHandle,
    session: State<Session>,
    parent: PathBuf,
    name: String,
) -> Res<CaseView> {
    allow(&app, session.create_in(&parent, &name)?)
}

#[tauri::command(async)]
fn open_case(app: AppHandle, session: State<Session>, dir: PathBuf) -> Res<CaseView> {
    allow(&app, session.open(&dir)?)
}

#[tauri::command(async)]
fn close_case(session: State<Session>) {
    session.close();
}

#[tauri::command(async)]
fn current_case(app: AppHandle, session: State<Session>) -> Res<Option<CaseView>> {
    session.current()?.map(|view| allow(&app, view)).transpose()
}

fn import(app: AppHandle, session: &Session, add: Vec<PathBuf>) -> Res<()> {
    session.start_import(add, move |event| {
        let event = match event {
            ImportEvent::Finished { view } => match allow(&app, view) {
                Ok(view) => ImportEvent::Finished { view },
                Err(message) => ImportEvent::Failed {
                    message,
                    view: None,
                },
            },
            other => other,
        };
        // If the window has gone there is nobody to tell.
        let _ = app.emit(IMPORT_EVENT, event);
    })
}

#[tauri::command(async)]
fn add_videos(app: AppHandle, session: State<Session>, paths: Vec<PathBuf>) -> Res<()> {
    import(app, &session, paths)
}

#[tauri::command(async)]
fn resume_import(app: AppHandle, session: State<Session>) -> Res<()> {
    import(app, &session, Vec::new())
}

#[tauri::command(async)]
fn cancel_import(session: State<Session>) {
    session.cancel_import();
}

#[tauri::command(async)]
fn remove_video(app: AppHandle, session: State<Session>, id: String) -> Res<CaseView> {
    allow(&app, session.remove_video(&id)?)
}

#[tauri::command(async)]
fn set_manual_offset(
    app: AppHandle,
    session: State<Session>,
    id: String,
    offset_s: Option<f64>,
) -> Res<CaseView> {
    allow(&app, session.set_manual_offset(&id, offset_s)?)
}

#[tauri::command(async)]
fn set_wall_clock(
    app: AppHandle,
    session: State<Session>,
    reading: Option<ClockReading>,
) -> Res<CaseView> {
    allow(&app, session.set_wall_clock(reading)?)
}

#[tauri::command(async)]
fn relocate_video(
    app: AppHandle,
    session: State<Session>,
    id: String,
    path: PathBuf,
) -> Res<CaseView> {
    allow(&app, session.relocate_video(&id, &path)?)
}

#[tauri::command(async)]
fn settings(session: State<Session>) -> Settings {
    session.settings()
}

#[tauri::command(async)]
fn set_ffmpeg_dir(session: State<Session>, dir: Option<PathBuf>) -> Res<Settings> {
    session.set_ffmpeg_dir(dir)
}
