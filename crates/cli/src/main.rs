//! Command-line harness for the core, for acceptance checks and debugging.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use plainview_core::case::{Case, SourceFile};
use plainview_core::export::{export, Format, Stamp, What};
use plainview_core::media::Tools;
use plainview_core::pipeline::{import_and_sync, Progress, Stage};
use plainview_core::sync::{Placement, SyncResult};
use plainview_core::transcript::{progress_of, transcribe_until, Transcript};
use plainview_speech::Whisper;
use serde::Serialize;
use serde_json::Value;

/// Sync a case from the command line and check the result.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Add videos to a case, sync it and print where each one sits.
    Sync {
        /// Case folder; created if there is no case in it.
        #[arg(long, value_name = "DIR")]
        case: PathBuf,
        /// Folder to search for ffmpeg and ffprobe before PATH.
        #[arg(long, value_name = "DIR")]
        ffmpeg_dir: Option<PathBuf>,
        #[arg(required = true, value_name = "VIDEO")]
        videos: Vec<PathBuf>,
    },
    /// Check a case's offsets against a reference file.
    Compare {
        /// Case folder.
        #[arg(long, value_name = "DIR")]
        case: PathBuf,
        /// JSON file with a `cameras` array of `file` and `offset`.
        #[arg(long, value_name = "FILE")]
        reference: PathBuf,
        /// Largest difference in seconds that passes.
        #[arg(long, value_name = "SECONDS", default_value_t = 0.05)]
        tolerance: f64,
    },
    /// Transcribe every audio track of a synced case, carrying on from
    /// whatever an earlier run finished. Ctrl-C loses at most the piece
    /// under way.
    Transcribe {
        /// Case folder.
        #[arg(long, value_name = "DIR")]
        case: PathBuf,
        /// A whisper.cpp model file.
        #[arg(long, value_name = "FILE")]
        model: PathBuf,
        /// Print each track's text when done.
        #[arg(long)]
        print: bool,
    },
    /// Write a transcript or the list of flags to a file, as the app does.
    Export {
        /// Case folder.
        #[arg(long, value_name = "DIR")]
        case: PathBuf,
        /// A video's id for its transcript, `all` for every recording's
        /// transcript in one, or `flags`.
        #[arg(long, value_name = "WHAT")]
        what: String,
        /// The file to write: `.txt`, `.pdf`, or for flags `.csv`. It must
        /// be outside the case folder.
        #[arg(long, value_name = "FILE")]
        to: PathBuf,
    },
}

/// One camera of the reference file.
struct Camera {
    file: String,
    offset_s: f64,
}

fn main() -> ExitCode {
    let outcome = match Cli::parse().command {
        Command::Sync {
            case,
            ffmpeg_dir,
            videos,
        } => sync(&case, ffmpeg_dir.as_deref(), &videos),
        Command::Compare {
            case,
            reference,
            tolerance,
        } => compare(&case, &reference, tolerance),
        Command::Transcribe { case, model, print } => transcribe(&case, &model, print),
        Command::Export { case, what, to } => write_export(&case, &what, &to),
    };
    outcome.unwrap_or_else(|message| {
        eprintln!("error: {message}");
        ExitCode::FAILURE
    })
}

fn write_export(case_dir: &Path, what: &str, to: &Path) -> Result<ExitCode, String> {
    let what = match what {
        "all" => What::AllTranscripts,
        "flags" => What::Flags,
        id => What::Transcript {
            source_id: id.to_string(),
        },
    };
    let format = match to.extension().and_then(|e| e.to_str()) {
        Some("txt") => Format::Text,
        Some("pdf") => Format::Pdf,
        Some("csv") => Format::Csv,
        _ => return Err("the file must end in .txt, .pdf or .csv".to_string()),
    };
    let stamp = Stamp::now(concat!(
        env!("CARGO_PKG_NAME"),
        " ",
        env!("CARGO_PKG_VERSION")
    ));
    export(case_dir, &what, format, to, &stamp).map_err(|e| e.to_string())?;
    println!("wrote {}", to.display());
    Ok(ExitCode::SUCCESS)
}

fn transcribe(case_dir: &Path, model: &Path, print: bool) -> Result<ExitCode, String> {
    let text = |e: plainview_core::Error| e.to_string();
    if progress_of(case_dir).map_err(text)?.is_empty() {
        return Err("the case has no synced audio to transcribe".to_string());
    }
    let mut whisper = Whisper::load(model).map_err(text)?;
    let started = std::time::Instant::now();
    let mut report = |tracks: &[plainview_core::transcript::TrackProgress]| {
        let (done, total) = tracks
            .iter()
            .fold((0.0, 0.0), |(d, t), p| (d + p.done_s, t + p.total_s));
        eprintln!(
            "{:.0} of {:.0} minutes of audio, after {:.0} s",
            done / 60.0,
            total / 60.0,
            started.elapsed().as_secs_f64()
        );
    };
    let never = std::sync::atomic::AtomicBool::new(false);
    transcribe_until(case_dir, &mut whisper, &mut report, &never).map_err(text)?;

    for track in progress_of(case_dir).map_err(text)? {
        let Some(t) = Transcript::open(case_dir, &track.source_id).map_err(text)? else {
            continue;
        };
        let words: usize = t.segments.iter().map(|s| s.words.len()).sum();
        println!(
            "{}: {} lines, {words} words, language {}, model {}",
            t.source_id,
            t.segments.len(),
            t.language,
            t.model
        );
        if print {
            for s in &t.segments {
                println!(
                    "  [{:8.2} {:8.2}] {:.2} {}",
                    s.start_s, s.end_s, s.confidence, s.text
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn sync(
    case_dir: &Path,
    ffmpeg_dir: Option<&Path>,
    videos: &[PathBuf],
) -> Result<ExitCode, String> {
    let tools = Tools::locate(ffmpeg_dir).map_err(|e| e.to_string())?;
    let mut reporting = None;
    let case = import_and_sync(case_dir, videos, &tools, &mut |p: Progress| {
        // One line as each step starts, not one per call.
        let step = (p.stage, p.source_id.map(str::to_string));
        if reporting.as_ref() != Some(&step) {
            eprintln!("{}", describe(p));
            reporting = Some(step);
        }
    })
    .map_err(|e| e.to_string())?;
    print_placements(&case, synced(&case)?);
    Ok(ExitCode::SUCCESS)
}

fn describe(progress: Progress) -> String {
    let stage = match progress.stage {
        Stage::Fingerprint => "fingerprint",
        Stage::Decode => "decode",
        Stage::Sync => "sync",
    };
    match progress.source_id {
        Some(id) => format!("{stage} {id}"),
        None => stage.to_string(),
    }
}

fn synced(case: &Case) -> Result<&SyncResult, String> {
    case.sync
        .as_ref()
        .ok_or_else(|| "the case has no sync result".to_string())
}

fn print_placements(case: &Case, sync: &SyncResult) {
    println!("file\toffset_s\trate\tsynced_via\tconfidence_z\tquality\tdrift\ttrack");
    for source in &case.sources {
        let Some(p) = placement(sync, source) else {
            continue;
        };
        println!(
            "{}\t{:.3}\t{:.6}\t{}\t{}\t{}\t{}\t{}",
            source.file_name,
            p.offset_s,
            p.rate,
            p.synced_via.as_deref().unwrap_or("-"),
            p.confidence_z
                .map_or("-".to_string(), |z| format!("{z:.1}")),
            serialized(&p.quality),
            serialized(&p.drift_status),
            p.track_id,
        );
    }
}

fn placement<'a>(sync: &'a SyncResult, source: &SourceFile) -> Option<&'a Placement> {
    sync.placements.iter().find(|p| p.source_id == source.id)
}

/// The name a plain enum variant has in `case.json`.
fn serialized(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => "-".to_string(),
    }
}

/// Prints one line per camera, and fails unless the case and the reference
/// have the same cameras at offsets within `tolerance`.
fn compare(case_dir: &Path, reference: &Path, tolerance: f64) -> Result<ExitCode, String> {
    let cameras = read_reference(reference)?;
    let case = Case::open(case_dir).map_err(|e| e.to_string())?;
    let sync = synced(&case)?;

    let mut unmatched: Vec<&SourceFile> = case.sources.iter().collect();
    let mut passed = true;
    let mut line = |file: &str, expected: Option<f64>, actual: Option<f64>| {
        let difference = expected.zip(actual).map(|(e, a)| a - e);
        let ok = difference.is_some_and(|d| d.abs() <= tolerance);
        passed &= ok;
        let seconds = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.3}"));
        println!(
            "{file}\t{}\t{}\t{}\t{}",
            seconds(expected),
            seconds(actual),
            seconds(difference),
            if ok { "ok" } else { "FAIL" }
        );
    };
    let offset = |source: &SourceFile| placement(sync, source).map(|p| p.offset_s);

    for camera in &cameras {
        let found = unmatched.iter().position(|s| s.file_name == camera.file);
        let source = found.map(|i| unmatched.remove(i));
        line(&camera.file, Some(camera.offset_s), source.and_then(offset));
    }
    for source in unmatched {
        line(&source.file_name, None, offset(source));
    }
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn read_reference(path: &Path) -> Result<Vec<Camera>, String> {
    let bad = |detail: String| format!("{}: {detail}", path.display());
    let bytes = fs::read(path).map_err(|e| bad(e.to_string()))?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|e| bad(e.to_string()))?;
    json["cameras"]
        .as_array()
        .ok_or_else(|| bad("no `cameras` array".to_string()))?
        .iter()
        .map(|camera| {
            Some(Camera {
                file: camera["file"].as_str()?.to_string(),
                offset_s: camera["offset"].as_f64()?,
            })
        })
        .collect::<Option<_>>()
        .ok_or_else(|| bad("every camera needs a `file` and an `offset`".to_string()))
}
