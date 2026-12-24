//! The commands the window can call. Each one hands over to [`Session`]; the
//! only work done here is letting the window load the open case's videos.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tauri::ipc::Invoke;
use tauri::{App, AppHandle, Emitter, Manager, State};

use plainview_core::export::{Format, What};
use plainview_core::review::{Aside, Line, Weighed};
use plainview_core::transcript::Transcriber;
use plainview_speech::Whisper;

use crate::models::ModelView;
use crate::session::{
    CaseView, ClockReading, ImportEvent, PutBack, QuoteView, RecentView, Res, SelfTestSet, Session,
    SpeechEvent, SpeechView,
};
use crate::store::{Settings, Store};
use crate::update::Update;

/// The event that carries an [`ImportEvent`] to the window.
const IMPORT_EVENT: &str = "import";
/// The event that carries a playback copy's progress, from 0 to 1.
const COPY_EVENT: &str = "copy";
/// The event that carries a [`SpeechEvent`] to the window.
const SPEECH_EVENT: &str = "speech";
/// The event that carries a model download's progress, in bytes.
const DOWNLOAD_EVENT: &str = "download";
/// Given on the command line, it runs the playback self-test, prints the
/// report and quits.
const SELF_TEST_FLAG: &str = "--self-test";
/// Given on the command line with a file to write, it says in that file
/// which ffmpeg and ffprobe the app would use and quits. A release build
/// checks its installers with it; a file, because a Windows app has no
/// terminal to print to.
const TOOLS_FLAG: &str = "--tools-report";

pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    let mut session = Session::new(Store::new(dir));
    // An installed app brings its own ffmpeg; one run from source does not.
    if let Ok(resources) = app.path().resource_dir() {
        let bundled = resources.join("ffmpeg").join("bin");
        if bundled.is_dir() {
            session = session.with_bundled_tools(bundled);
        }
    }
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == TOOLS_FLAG) {
        let report = match session.tools() {
            Ok(tools) => format!("{}\n{}\n", tools.ffmpeg.display(), tools.ffprobe.display()),
            Err(e) => format!("error: {e}\n"),
        };
        let written = args.next().map(|file| std::fs::write(file, &report));
        std::process::exit(
            if matches!(written, Some(Ok(()))) && !report.starts_with("error") {
                0
            } else {
                1
            },
        );
    }
    // A case folder given on the command line is opened straight away. If it
    // cannot be, the app starts on its list of cases as usual.
    if let Some(arg) = std::env::args_os().nth(1).filter(|a| a != SELF_TEST_FLAG) {
        let _ = session.open(&PathBuf::from(arg));
    }
    app.manage(session);
    // A web view stops drawing while its window is covered, which would spoil
    // the measurements of a test run started from a terminal.
    if self_test_only() {
        if let Some(window) = app.get_webview_window("main") {
            window.set_always_on_top(true)?;
            window.set_focus()?;
        }
    }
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
        make_playback_copy,
        drop_playback_copy,
        set_language,
        start_transcription,
        stop_transcription,
        transcription,
        lines,
        edit_line,
        label_lines,
        split_line,
        merge_line,
        set_aside,
        weigh_set_aside,
        put_back,
        add_speaker,
        rename_speaker,
        remove_speaker,
        add_flag,
        set_flag_note,
        remove_flag,
        quotes,
        export,
        set_check_updates,
        check_update,
        drop_transcript,
        models,
        download_model,
        cancel_download,
        set_model,
        self_test_set,
        self_test_only,
        self_test_done,
        app_version,
        note,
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

#[derive(Clone, serde::Serialize)]
struct CopyProgress<'a> {
    id: &'a str,
    done: f64,
}

#[tauri::command(async)]
fn make_playback_copy(
    app: AppHandle,
    session: State<Session>,
    id: String,
    max_height: Option<u32>,
) -> Res<CaseView> {
    let mut report = |done: f64| {
        let _ = app.emit(COPY_EVENT, CopyProgress { id: &id, done });
    };
    let view = session.make_playback_copy(&id, max_height, &mut report)?;
    allow(&app, view)
}

#[tauri::command(async)]
fn drop_playback_copy(app: AppHandle, session: State<Session>, id: String) -> Res<CaseView> {
    allow(&app, session.drop_playback_copy(&id)?)
}

#[tauri::command(async)]
fn set_language(
    app: AppHandle,
    session: State<Session>,
    language: Option<String>,
) -> Res<CaseView> {
    allow(&app, session.set_language(language)?)
}

/// Starts transcribing the open case with the model `model`, which must
/// already be on this computer.
#[tauri::command(async)]
fn start_transcription(app: AppHandle, session: State<Session>, model: String) -> Res<()> {
    let path = session.model_path(&model)?;
    session.start_transcription(
        Box::new(move || Whisper::load(&path).map(|w| Box::new(w) as Box<dyn Transcriber>)),
        move |event: SpeechEvent| {
            // If the window has gone there is nobody to tell.
            let _ = app.emit(SPEECH_EVENT, event);
        },
    )
}

#[tauri::command(async)]
fn stop_transcription(session: State<Session>) {
    session.stop_transcription();
}

#[tauri::command(async)]
fn transcription(session: State<Session>) -> Res<SpeechView> {
    session.transcription()
}

#[tauri::command(async)]
fn lines(session: State<Session>, id: String) -> Res<Vec<Line>> {
    session.lines(&id)
}

#[tauri::command(async)]
fn edit_line(
    session: State<Session>,
    id: String,
    first: usize,
    text: Option<String>,
) -> Res<Vec<Line>> {
    session.edit_line(&id, first, text)
}

#[tauri::command(async)]
fn label_lines(
    session: State<Session>,
    id: String,
    firsts: Vec<usize>,
    speaker: Option<String>,
) -> Res<Vec<Line>> {
    session.label_lines(&id, &firsts, speaker)
}

#[tauri::command(async)]
fn split_line(session: State<Session>, id: String, first: usize, before: usize) -> Res<Vec<Line>> {
    session.split_line(&id, first, before)
}

#[tauri::command(async)]
fn merge_line(session: State<Session>, id: String, first: usize) -> Res<Vec<Line>> {
    session.merge_line(&id, first)
}

#[tauri::command(async)]
fn set_aside(session: State<Session>, id: String) -> Res<Vec<Aside>> {
    session.set_aside(&id)
}

#[tauri::command(async)]
fn weigh_set_aside(session: State<Session>, id: String, name: String) -> Res<Weighed> {
    session.weigh_set_aside(&id, &name)
}

#[tauri::command(async)]
fn put_back(session: State<Session>, id: String, name: String) -> Res<PutBack> {
    session.put_back(&id, &name)
}

#[tauri::command(async)]
fn add_speaker(app: AppHandle, session: State<Session>, name: String) -> Res<CaseView> {
    allow(&app, session.add_speaker(&name)?)
}

#[tauri::command(async)]
fn rename_speaker(
    app: AppHandle,
    session: State<Session>,
    id: String,
    name: String,
) -> Res<CaseView> {
    allow(&app, session.rename_speaker(&id, &name)?)
}

#[tauri::command(async)]
fn remove_speaker(app: AppHandle, session: State<Session>, id: String) -> Res<CaseView> {
    allow(&app, session.remove_speaker(&id)?)
}

#[tauri::command(async)]
fn drop_transcript(session: State<Session>, id: String) -> Res<SpeechView> {
    session.drop_transcript(&id)
}

#[tauri::command(async)]
fn models(session: State<Session>) -> Vec<ModelView> {
    session.models()
}

#[derive(Clone, serde::Serialize)]
struct DownloadProgress<'a> {
    id: &'a str,
    bytes: u64,
}

/// Fetches a speech model. This is the app's one use of the network, and it
/// happens only when the user asks for it here.
#[tauri::command(async)]
fn download_model(app: AppHandle, session: State<Session>, id: String) -> Res<Vec<ModelView>> {
    let mut last = std::time::Instant::now();
    let mut report = |bytes: u64| {
        if bytes == 0 || last.elapsed().as_millis() >= 200 {
            last = std::time::Instant::now();
            let _ = app.emit(DOWNLOAD_EVENT, DownloadProgress { id: &id, bytes });
        }
    };
    session.download_model(&id, &mut report)
}

#[tauri::command(async)]
fn cancel_download(session: State<Session>) {
    session.cancel_download();
}

#[tauri::command(async)]
fn set_model(session: State<Session>, id: Option<String>) -> Res<Settings> {
    session.set_model(id)
}

#[tauri::command(async)]
fn self_test_set(app: AppHandle, session: State<Session>) -> Res<SelfTestSet> {
    let set = session.self_test_set()?;
    let scope = app.asset_protocol_scope();
    for clip in &set.clips {
        scope.allow_file(&clip.path).map_err(|e| e.to_string())?;
    }
    Ok(set)
}

/// Whether the app was started only to run the self-test.
#[tauri::command(async)]
fn self_test_only() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == SELF_TEST_FLAG)
}

/// Takes the self-test's report. An app started only for the test prints it
/// and quits, with a failing status if the test did not pass.
#[tauri::command(async)]
fn self_test_done(app: AppHandle, report: String, passed: bool) {
    if self_test_only() {
        println!("{report}");
        app.exit(if passed { 0 } else { 1 });
    }
}

/// The transcript line a flag is made from: the video whose transcript it
/// is in, and its first word.
#[derive(serde::Deserialize)]
struct FlaggedLine {
    source_id: String,
    first: usize,
}

#[tauri::command(async)]
fn add_flag(
    app: AppHandle,
    session: State<Session>,
    source_id: String,
    local_s: f64,
    note: String,
    line: Option<FlaggedLine>,
) -> Res<CaseView> {
    let line = line.map(|l| (l.source_id, l.first));
    allow(&app, session.add_flag(&source_id, local_s, &note, line)?)
}

#[tauri::command(async)]
fn set_flag_note(
    app: AppHandle,
    session: State<Session>,
    id: String,
    note: String,
) -> Res<CaseView> {
    allow(&app, session.set_flag_note(&id, &note)?)
}

#[tauri::command(async)]
fn remove_flag(app: AppHandle, session: State<Session>, id: String) -> Res<CaseView> {
    allow(&app, session.remove_flag(&id)?)
}

#[tauri::command(async)]
fn quotes(session: State<Session>) -> Res<BTreeMap<String, QuoteView>> {
    session.quotes()
}

/// Writes a transcript or the list of flags to a file the user has chosen.
#[tauri::command(async)]
fn export(
    app: AppHandle,
    session: State<Session>,
    what: What,
    format: Format,
    to: PathBuf,
) -> Res<()> {
    let info = app.package_info();
    let name = app.config().product_name.clone();
    let made_with = format!("{} {}", name.unwrap_or(info.name.clone()), info.version);
    session.export(&what, format, &to, &made_with)
}

#[tauri::command(async)]
fn set_check_updates(session: State<Session>, allowed: bool) -> Res<Settings> {
    session.set_check_updates(allowed)
}

/// A newer released version, if the user lets the app ask and there is one.
#[tauri::command(async)]
fn check_update(app: AppHandle, session: State<Session>) -> Res<Option<Update>> {
    let info = app.package_info();
    // The server is told the program's name and version, as any is.
    let agent = format!("{}/{}", info.name, info.version);
    session.check_update(
        env!("CARGO_PKG_REPOSITORY"),
        &info.version.to_string(),
        &agent,
    )
}

#[tauri::command(async)]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Writes a line of diagnostics to the terminal the app was started from.
/// Nobody sees it otherwise; it is never sent anywhere.
#[tauri::command(async)]
fn note(line: String) {
    eprintln!("{line}");
}
