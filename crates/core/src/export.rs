//! Files for other people to read: a video's transcript, every camera's
//! transcript in one, and the list of flags.
//!
//! Each says which original recordings it is about, by name and fingerprint,
//! and gives every time as a position in one of those files, so that anyone
//! can find the moment in the recording itself. What a document says is made
//! once, as rows of text ([`document`]); the text file and the PDF are both
//! those rows.

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Deserialize;

use crate::case::{
    clock_plus, create_fresh, io_error, now_rfc3339, remove_if_present, Case, Flag, SourceFile,
};
use crate::pdf::{self, Row, COLUMNS};
use crate::review::{self, Line, Review};
use crate::transcript::{tracked, Transcript};
use crate::{Error, Result};

/// Said at the head of every transcript.
const MACHINE_MADE: &str = "This transcript was made by a speech-recognition model. It can \
    contain errors and nobody has certified it. Lines marked * were corrected by a person. \
    Lines marked ? are ones the model was unsure of. Check anything that matters against the \
    recording.";
/// Said at the head of a list of flags.
const QUOTES_MACHINE_MADE: &str = "Notes are the reviewer's own words. Quotes come from a \
    transcript made by a speech-recognition model. It can contain errors and nobody has \
    certified it. A quote marked * was corrected by a person. Check anything that matters \
    against the recording.";

/// What made an export and when.
#[derive(Clone, Debug)]
pub struct Stamp {
    /// The app's name and version.
    pub app: String,
    /// RFC 3339 UTC.
    pub at: String,
}

impl Stamp {
    /// A stamp for an export made now by `app`, its name and version.
    pub fn now(app: &str) -> Stamp {
        Stamp {
            app: app.to_string(),
            at: now_rfc3339(),
        }
    }
}

/// What to export.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    /// What is said in one video, timed by that video's own file.
    Transcript {
        source_id: String,
    },
    /// What is said on every audio track, in the order it was said.
    AllTranscripts,
    Flags,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Text,
    Pdf,
    /// For the list of flags only.
    Csv,
}

/// Where a source sits on the timeline: `local = (T - offset) * rate`.
#[derive(Clone, Copy)]
struct Place {
    offset: f64,
    rate: f64,
}

impl Place {
    fn timeline(self, local: f64) -> f64 {
        local / self.rate + self.offset
    }

    fn local(self, t: f64) -> f64 {
        (t - self.offset) * self.rate
    }
}

/// A case with what is needed to say when things happened.
struct Timed<'a> {
    case: &'a Case,
}

impl Timed<'_> {
    fn place(&self, source_id: &str) -> Option<Place> {
        let placements = &self.case.sync.as_ref()?.placements;
        let found = placements.iter().find(|p| p.source_id == source_id)?;
        Some(Place {
            offset: found.offset_s,
            rate: found.rate,
        })
    }

    /// The recorder's clock at timeline time `t`, if a reading was taken.
    fn clock(&self, t: f64) -> Option<String> {
        let reading = self.case.wall_clock.as_ref()?;
        let read_at = self.place(&reading.source_id)?.timeline(reading.local_s);
        clock_plus(&reading.at, (t - read_at).floor() as i64)
    }

    /// `[HH:MM:SS] ` for timeline time `t`, or nothing without a reading.
    fn clock_mark(&self, t: f64) -> String {
        self.clock(t)
            .map_or_else(String::new, |c| format!(" [{}]", &c[11..]))
    }

    fn source(&self, id: &str) -> Option<&SourceFile> {
        self.case.sources.iter().find(|s| s.id == id)
    }

    /// Where each source that was recording at timeline time `t` then was,
    /// in seconds into its own file.
    fn positions(&self, t: f64) -> Vec<(&SourceFile, f64)> {
        self.case
            .sources
            .iter()
            .filter_map(|s| {
                let local = self.place(&s.id)?.local(t);
                (local >= 0.0 && local <= s.duration_s).then_some((s, local))
            })
            .collect()
    }
}

/// Seconds as `H:MM:SS`, rounded down.
pub fn hms(seconds: f64) -> String {
    let s = (seconds + 1e-6).max(0.0).floor() as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Seconds as `H:MM:SS.t`, rounded down to a tenth.
fn hms_tenths(seconds: f64) -> String {
    let tenths = ((seconds + 1e-6).max(0.0) * 10.0).floor() as u64;
    format!("{}.{}", hms(tenths as f64 / 10.0), tenths % 10)
}

/// `text` in rows of at most [`COLUMNS`] characters, broken at spaces. The
/// first row begins with `lead` and the others are indented to match it. A
/// word too long for a row is cut.
pub fn wrap(lead: &str, text: &str) -> Vec<String> {
    let indent = " ".repeat(lead.chars().count().min(COLUMNS / 2));
    let lead: String = lead.chars().take(COLUMNS / 2).collect();
    let room = COLUMNS - indent.len();
    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    let mut used = 0;
    let end = |row: &mut String, rows: &mut Vec<String>| {
        let start = if rows.is_empty() { &lead } else { &indent };
        rows.push(format!("{start}{row}").trim_end().to_string());
        row.clear();
    };
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        loop {
            let gap = usize::from(used > 0);
            if used + gap + word.len() <= room {
                if gap == 1 {
                    row.push(' ');
                }
                row.extend(word.iter());
                used += gap + word.len();
                break;
            }
            if used > 0 {
                end(&mut row, &mut rows);
                used = 0;
            } else {
                // Longer than a whole row: as much as fits, then the rest.
                row.extend(word.drain(..room));
                end(&mut row, &mut rows);
            }
        }
    }
    if used > 0 || rows.is_empty() {
        end(&mut row, &mut rows);
    }
    rows
}

fn plain(rows: &mut Vec<Row>, lead: &str, text: &str) {
    rows.extend(wrap(lead, text).into_iter().map(Row::plain));
}

fn bold(rows: &mut Vec<Row>, text: &str) {
    rows.extend(wrap("", text).into_iter().map(Row::bold));
}

fn blank(rows: &mut Vec<Row>) {
    rows.push(Row::plain(""));
}

/// One audio track's transcript, with the lines as the reviewer has them.
struct Heard {
    source_id: String,
    machine: Transcript,
    lines: Vec<Line>,
}

/// The transcripts of the case, one for each track that has any.
fn heard(case: &Case, dir: &Path) -> Result<Vec<Heard>> {
    let mut out = Vec::new();
    for (source_id, machine) in tracked(case, dir)? {
        let Some(machine) = machine else {
            continue;
        };
        let review = Review::on(dir, machine, &case.speakers)?;
        out.push(Heard {
            source_id,
            lines: review.lines()?,
            machine: review.into_machine(),
        });
    }
    Ok(out)
}

/// The start of every document: what it is, the recordings it is about,
/// and what made it.
fn head(title: &str, timed: &Timed, used: &[&Heard], stamp: &Stamp) -> Vec<Row> {
    let case = timed.case;
    let mut rows = Vec::new();
    bold(&mut rows, title);
    plain(&mut rows, "Case: ", &case.name);
    blank(&mut rows);
    bold(&mut rows, "Recordings");
    for source in &case.sources {
        plain(&mut rows, "  ", &source.file_name);
        plain(&mut rows, "    SHA-256 ", &source.sha256);
        plain(&mut rows, "    Length ", &hms(source.duration_s));
    }
    blank(&mut rows);
    for heard in used {
        let name = timed
            .source(&heard.source_id)
            .map_or(heard.source_id.as_str(), |s| s.file_name.as_str());
        let mut said = format!(
            "speech model {}, language {}",
            heard.machine.model, heard.machine.language
        );
        if !heard.machine.complete {
            let done = heard.machine.done_samples as f64 / f64::from(crate::SR);
            said.push_str(&format!(
                ". NOT FINISHED: transcribed only as far as {}",
                hms(done)
            ));
        }
        plain(
            &mut rows,
            "",
            &format!("Sound of {name} transcribed with {said}."),
        );
    }
    plain(
        &mut rows,
        "",
        &format!("Made {} with {}.", stamp.at, stamp.app),
    );
    if let Some(reading) = &case.wall_clock {
        let name = timed
            .source(&reading.source_id)
            .map_or("a recording", |s| s.file_name.as_str());
        plain(
            &mut rows,
            "",
            &format!(
                "Times in [ ] are the recorder's own clock, going by what the reviewer read \
                 off the picture of {name} at {}. They are in whatever time zone that clock \
                 was set to.",
                hms(reading.local_s)
            ),
        );
    }
    blank(&mut rows);
    rows
}

/// `*` for a line a person corrected, `?` for one the model was unsure of.
fn mark(line: &Line) -> char {
    if line.edited {
        '*'
    } else if line.low {
        '?'
    } else {
        ' '
    }
}

/// What a line says, with who said it.
fn said(case: &Case, line: &Line) -> String {
    let who = line
        .speaker
        .as_ref()
        .and_then(|id| case.speakers.iter().find(|s| s.id == *id));
    match who {
        Some(speaker) => format!("{}: {}", speaker.name, line.text),
        None => line.text.clone(),
    }
}

fn transcript(timed: &Timed, all: &[Heard], source_id: &str, stamp: &Stamp) -> Result<Vec<Row>> {
    let case = timed.case;
    let source = timed
        .source(source_id)
        .ok_or_else(|| Error::Export(format!("there is no video with id {source_id}")))?;
    let track = case
        .sync
        .iter()
        .flat_map(|sync| &sync.tracks)
        .find(|t| t.source_ids.iter().any(|id| id == source_id));
    let heard = track
        .and_then(|t| all.iter().find(|h| t.source_ids.contains(&h.source_id)))
        .ok_or_else(|| Error::Export(format!("{} has no transcript yet", source.file_name)))?;
    let places = (timed.place(&heard.source_id), timed.place(source_id));
    let (Some(from), Some(to)) = places else {
        return Err(Error::Export("the videos are not lined up".to_string()));
    };

    let mut rows = head(
        &format!("Transcript of {}", source.file_name),
        timed,
        &[heard],
        stamp,
    );
    plain(&mut rows, "", MACHINE_MADE);
    blank(&mut rows);
    plain(
        &mut rows,
        "",
        &format!(
            "Each line begins with its position in {}, as hours, minutes and seconds from \
             the start of that file.",
            source.file_name
        ),
    );
    if heard.source_id != source_id {
        let other = timed
            .source(&heard.source_id)
            .map_or("another video", |s| s.file_name.as_str());
        plain(
            &mut rows,
            "",
            &format!(
                "This video carries the same sound recording as {other}, which is the one \
                 that was transcribed. Positions have been converted to this file."
            ),
        );
    }
    blank(&mut rows);
    for line in &heard.lines {
        let t = from.timeline(line.start_s);
        // Its own time where it is the transcribed file, with nothing
        // lost to arithmetic.
        let local = if heard.source_id == source_id {
            line.start_s
        } else {
            to.local(t)
        };
        if local < 0.0 || local > source.duration_s {
            continue;
        }
        let lead = format!("{}{}{} ", hms(local), timed.clock_mark(t), mark(line));
        plain(&mut rows, &lead, &said(case, line));
    }
    Ok(rows)
}

fn all_transcripts(timed: &Timed, all: &[Heard], stamp: &Stamp) -> Result<Vec<Row>> {
    if all.is_empty() {
        return Err(Error::Export(
            "nothing has been transcribed yet".to_string(),
        ));
    }
    let used: Vec<&Heard> = all.iter().collect();
    let mut rows = head("Transcript of all recordings", timed, &used, stamp);
    plain(&mut rows, "", MACHINE_MADE);
    blank(&mut rows);
    plain(
        &mut rows,
        "",
        "Lines are in the order they were said. Each begins with the time since the \
         start of the earliest recording, then names the recording it was heard on and \
         its position in that file.",
    );
    blank(&mut rows);

    let mut lines: Vec<(f64, &Heard, &Line)> = Vec::new();
    for heard in all {
        let place = timed
            .place(&heard.source_id)
            .ok_or_else(|| Error::Export("the videos are not lined up".to_string()))?;
        lines.extend(
            heard
                .lines
                .iter()
                .map(|l| (place.timeline(l.start_s), heard, l)),
        );
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (t, heard, line) in lines {
        let name = timed
            .source(&heard.source_id)
            .map_or(heard.source_id.as_str(), |s| s.file_name.as_str());
        let lead = format!("{}{}{} ", hms(t), timed.clock_mark(t), mark(line));
        plain(
            &mut rows,
            &lead,
            &format!("{name} at {}", hms(line.start_s)),
        );
        plain(&mut rows, "    ", &said(timed.case, line));
    }
    Ok(rows)
}

/// A flag with what is needed to list it.
struct Listed<'a> {
    flag: &'a Flag,
    /// Its timeline time; `None` if its recording is no longer in the case
    /// or is not lined up.
    t: Option<f64>,
    /// Its quote as it now reads, and whether a person corrected it.
    quote: Option<(String, bool)>,
}

/// The flags in the order of their moments, those with no moment last.
fn listed<'a>(timed: &Timed<'a>, dir: &Path) -> Result<Vec<Listed<'a>>> {
    let flags = &timed.case.flags;
    let quotes: Vec<_> = flags.iter().filter_map(|f| f.quote.as_ref()).collect();
    let mut quoted = review::quoted(dir, &quotes)?.into_iter();
    let mut out = Vec::new();
    for flag in flags {
        let placed = timed
            .source(&flag.source_id)
            .and(timed.place(&flag.source_id));
        out.push(Listed {
            flag,
            t: placed.map(|p| p.timeline(flag.local_s)),
            quote: flag.quote.as_ref().and_then(|_| quoted.next()),
        });
    }
    out.sort_by(|a, b| match (a.t, b.t) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (a, b) => b.is_some().cmp(&a.is_some()),
    });
    Ok(out)
}

fn flags(timed: &Timed, dir: &Path, stamp: &Stamp) -> Result<Vec<Row>> {
    let case = timed.case;
    let all = heard(case, dir)?;
    let quoted: Vec<&Heard> = all
        .iter()
        .filter(|h| {
            let from = |f: &Flag| f.quote.as_ref().is_some_and(|q| q.source_id == h.source_id);
            case.flags.iter().any(from)
        })
        .collect();
    let mut rows = head("Flagged moments", timed, &quoted, stamp);
    plain(&mut rows, "", QUOTES_MACHINE_MADE);
    blank(&mut rows);
    plain(
        &mut rows,
        "",
        "Each moment is given as the time since the start of the earliest recording, and \
         then as a position in every recording that was running at that moment.",
    );
    let list = listed(timed, dir)?;
    if list.is_empty() {
        blank(&mut rows);
        plain(&mut rows, "", "No moments have been flagged.");
    }
    let mut gone_said = false;
    for (i, item) in list.iter().enumerate() {
        blank(&mut rows);
        if item.t.is_none() && !gone_said {
            bold(
                &mut rows,
                "Flags on recordings that are no longer in the case",
            );
            blank(&mut rows);
            gone_said = true;
        }
        let number = i + 1;
        match item.t {
            Some(t) => bold(
                &mut rows,
                &format!("{number}. {}{}", hms_tenths(t), timed.clock_mark(t)),
            ),
            None => bold(&mut rows, &format!("{number}.")),
        }
        let note = if item.flag.note.is_empty() {
            "(none)"
        } else {
            &item.flag.note
        };
        plain(&mut rows, "   Note: ", note);
        if let Some((text, corrected)) = &item.quote {
            let lead = if *corrected {
                "   Quote*: "
            } else {
                "   Quote: "
            };
            plain(&mut rows, lead, text);
        }
        match item.t {
            Some(t) => {
                for (source, local) in timed.positions(t) {
                    let at = format!("{} at {}", source.file_name, hms_tenths(local));
                    plain(&mut rows, "   In ", &at);
                }
            }
            None => plain(
                &mut rows,
                "   ",
                &format!(
                    "At {} of the recording known to the case as {}.",
                    hms_tenths(item.flag.local_s),
                    item.flag.source_id
                ),
            ),
        }
    }
    Ok(rows)
}

/// What an export says, as rows of at most [`COLUMNS`] characters.
pub fn document(case_dir: &Path, what: &What, stamp: &Stamp) -> Result<Vec<Row>> {
    let case = Case::open(case_dir)?;
    let timed = Timed { case: &case };
    match what {
        What::Transcript { source_id } => {
            transcript(&timed, &heard(&case, case_dir)?, source_id, stamp)
        }
        What::AllTranscripts => all_transcripts(&timed, &heard(&case, case_dir)?, stamp),
        What::Flags => flags(&timed, case_dir, stamp),
    }
}

/// One cell of a CSV file.
fn cell(text: &str) -> String {
    let plain = !text.contains([',', '"', '\n', '\r']) && text.trim() == text;
    if plain {
        text.to_string()
    } else {
        format!("\"{}\"", text.replace('"', "\"\""))
    }
}

/// The list of flags as a table: what a document's head says in rows that
/// begin with `#`, then a row of headings and a row for each flag.
pub fn flags_csv(case_dir: &Path, stamp: &Stamp) -> Result<String> {
    let case = Case::open(case_dir)?;
    let timed = Timed { case: &case };
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut note = |cells: &[&str]| table.push(cells.iter().map(|c| c.to_string()).collect());
    note(&["# Flagged moments"]);
    note(&["# Case", &case.name]);
    for source in &case.sources {
        let length = hms(source.duration_s);
        note(&[
            "# Recording",
            &source.file_name,
            "SHA-256",
            &source.sha256,
            "Length",
            &length,
        ]);
    }
    for heard in heard(&case, case_dir)? {
        let name = timed
            .source(&heard.source_id)
            .map_or(heard.source_id.clone(), |s| s.file_name.clone());
        let (model, language) = (&heard.machine.model, &heard.machine.language);
        note(&[
            "# Transcript",
            &name,
            "Speech model",
            model,
            "Language",
            language,
        ]);
    }
    note(&["# Made", &stamp.at, &stamp.app]);
    note(&["# About", QUOTES_MACHINE_MADE]);

    let mut headings: Vec<String> = [
        "Number",
        "Time from start of earliest recording",
        "Clock time",
        "Note",
        "Quote",
        "Quote corrected by a person",
    ]
    .iter()
    .map(|h| h.to_string())
    .collect();
    headings.extend(
        case.sources
            .iter()
            .map(|s| format!("Position in {}", s.file_name)),
    );
    headings.push("Recording no longer in the case".to_string());
    table.push(headings);

    for (i, item) in listed(&timed, case_dir)?.iter().enumerate() {
        let mut row = vec![
            (i + 1).to_string(),
            item.t.map_or_else(String::new, hms_tenths),
            item.t.and_then(|t| timed.clock(t)).unwrap_or_default(),
            item.flag.note.clone(),
            item.quote
                .as_ref()
                .map_or_else(String::new, |q| q.0.clone()),
            item.quote
                .as_ref()
                .map_or("", |q| if q.1 { "yes" } else { "no" })
                .to_string(),
        ];
        let positions = item.t.map_or_else(Vec::new, |t| timed.positions(t));
        for source in &case.sources {
            let at = positions.iter().find(|(s, _)| s.id == source.id);
            row.push(at.map_or_else(String::new, |(_, local)| hms_tenths(*local)));
        }
        row.push(match item.t {
            Some(_) => String::new(),
            None => format!(
                "{} at {}",
                item.flag.source_id,
                hms_tenths(item.flag.local_s)
            ),
        });
        table.push(row);
    }

    // The mark at the start tells spreadsheet programs that this is UTF-8.
    let mut out = String::from("\u{feff}");
    for row in table {
        let cells: Vec<String> = row.iter().map(|c| cell(c)).collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    Ok(out)
}

/// Whether `a` and `b` are one file or folder, going by where they really
/// are when that can be told.
fn same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Writes an export to the file `to`, replacing one that is there.
///
/// Refused with [`Error::Export`]: a place inside the case folder, the
/// place of one of the case's videos, a table of anything but flags, and a
/// PDF of writing it cannot show.
pub fn export(
    case_dir: &Path,
    what: &What,
    format: Format,
    to: &Path,
    stamp: &Stamp,
) -> Result<()> {
    let case = Case::open(case_dir)?;
    let refuse = |why: &str| Err(Error::Export(why.to_string()));
    let (Some(folder), Some(name)) = (to.parent(), to.file_name()) else {
        return refuse("that is not a place for a file");
    };
    let folder = fs::canonicalize(folder).map_err(|e| io_error(folder, e))?;
    let to = folder.join(name);
    if case.sources.iter().any(|s| same(&s.path, &to)) {
        return refuse("that is one of the case's videos, which are never written to");
    }
    let inside = fs::canonicalize(case_dir).is_ok_and(|dir| folder.starts_with(dir));
    if inside {
        return refuse("choose a place outside the case folder, which holds the app's own files");
    }

    let bytes = match format {
        Format::Csv if *what == What::Flags => flags_csv(case_dir, stamp)?.into_bytes(),
        Format::Csv => return refuse("only the list of flags can be a table"),
        Format::Text => {
            let mut text = String::new();
            for row in document(case_dir, what, stamp)? {
                text.push_str(&row.text);
                text.push('\n');
            }
            text.into_bytes()
        }
        Format::Pdf => {
            let rows = document(case_dir, what, stamp)?;
            let title = rows.first().map_or("", |r| r.text.as_str());
            let foot = format!("{} - {title}", case.name);
            pdf::render(&rows, title, &foot)?
        }
    };

    let mut part = name.to_os_string();
    part.push(".part");
    let part = folder.join(part);
    let mut file = create_fresh(&part)?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    // Windows cannot rename a file that is still open.
    drop(file);
    let moved = written.and_then(|()| fs::rename(&part, &to));
    if let Err(e) = moved {
        remove_if_present(&part)?;
        return Err(io_error(&to, e));
    }
    Ok(())
}
