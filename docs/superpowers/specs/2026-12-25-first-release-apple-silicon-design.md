# First release, for Apple Silicon Macs: design

Date: 2026-12-25. Status: awaiting the project owner's approval.

Lines marked **(call)** are decisions made while writing this up, not ones the project owner stated. They are open to correction.

## Intent

Versions 0.1.0 and 0.2.0 are public test builds that nobody has used as installed. The owner wants a first real release, and wants it only where the project can stand behind it: Macs with Apple Silicon, the one kind of computer the app has been run on by a person. Windows, Intel Macs and Linux stay on the 0.2.0 test build until someone confirms them on real hardware.

The release is built on the owner's Mac and published by hand. It does not depend on GitHub's machines: the Apple Silicon job there failed on 0.2.0, and that disk image was already made locally.

## Goals

1. Version 0.3.0 is published as a full release (not a "pre-release") holding one installer, the Apple Silicon disk image, built on the owner's Mac from the tagged commit.
2. Before it is published, the installed copy from that disk image has been taken through a whole case by a person on this Mac: install, add videos, watch in step, transcribe, correct, flag, export, reopen.
3. Making a Mac release is one command plus the owner's own publishing step, so the next one does not repeat a list of hand steps.
4. A person on a system this release has no file for is not told a newer version is out for them.
5. The README and the plans say truthfully what has and has not been checked after this.

## Non-goals

- Signing or notarizing. This release is unsigned, as decided by the owner. It is the natural next release.
- Releasing or re-testing Windows, Intel Mac or Linux installers. 0.2.0 stays as their test build and is not edited or removed.
- New features, and fixes to anything the hand check does not show to be broken.
- Automatic updates. The app still only tells the user and installs nothing.

## Anti-goals

- **Publishing what was not used.** The file that is published is the same file that was installed and checked, byte for byte (same SHA-256), not a rebuild.
- **Real case material in the repo.** The hand check uses the owner's recordings; their names, contents, transcripts, exports and any screenshot of them stay outside the repo, its commits, the release notes and any issue. Findings are written in general terms ("a 704x480 file showed no picture").
- **Pushing or publishing unasked.** The script never pushes a tag and never publishes. The owner pushes the tag and presses publish.
- **A new network use.** The update check stays one request to the same address, sending nothing more than it does now.

## Constraints

- All the rules in `CLAUDE.md` hold: argument lists not shell strings in the app, the app's name kept out of code and messages, conventional commits, no AI attribution, pnpm only.
- The Mac has no signing identity; the build is ad-hoc signed (`"signingIdentity": "-"` in `tauri.release.conf.json`), as 0.2.0 was.
- The owner works on this Mac while sessions run. No full-screen captures; the self-test window stays on top for about 40 seconds, so say so before running it. Looking at the window is the owner's part.
- GitHub marks a whole release as a test version or not, never one file in it.

## Approaches considered

| Approach | Trade-off | Outcome |
|---|---|---|
| A. Check and publish with no code changes: build by the README's steps, cover the update notice with a line in the release notes, cancel the workflow's run on the tag by hand | Fastest. The next release repeats the hand steps, and Windows and Linux users get a notice that leads to no file | Not chosen |
| **B. The same check, plus a release script for the Mac, a workflow that no longer drafts on a tag, and an update check that knows which files a release has** | About a day more. The update change helps only from 0.3.0 on, so the release notes still carry a line for people on 0.2.0 | **Chosen by the project owner**, unsigned, numbered 0.3.0 |
| C. B plus signing and notarizing | Removes the "Open Anyway" step, which matters most to the people this is for. Needs a paid Apple Developer account, and signing the two ffmpeg programs inside the app has never been tried | Left for the release after this one |

The owner named the script and the update check when choosing. The workflow change is included **(call)** because without it the tag push drafts a second release under the same tag.

## Design

### 1. The update check knows what a release holds

Today `update::check_at` reports the highest version among the newest releases to everyone. Change: a release counts only if it has a file for this kind of computer, judged from the `name` of each entry in the release's `assets` list in the answer GitHub already sends.

| This computer | A release counts if a file's name ends in |
|---|---|
| macOS, Apple Silicon | `_aarch64.dmg` |
| macOS, Intel | `_x64.dmg` |
| Windows | `-setup.exe` |
| Linux | `.deb`, `.rpm` or `.AppImage` (any one) |

- The kind of computer is passed in to the function that chooses, so tests can ask as each system **(call)**; the app passes the one it was built for.
- A release with no `assets` list, or an empty one, does not count.
- Everything else stays: drafts ignored, test versions included and marked, the page address never taken from the answer, one request.
- Tests in `crates/app/tests/update.rs`, with the local server already there: a newer release with only a Mac file is offered on Apple Silicon and not on Windows, Linux or an Intel Mac; an older release that does have this system's file is offered when it is still newer than the running version; a release with no files is never offered.

Result once 0.3.0 is out: a Mac on 0.3.0 or later sees future Mac releases; a Windows or Linux copy built from 0.3.0 or later sees only releases with its file. Installed 0.2.0 copies on any system that allowed the check will still be told about 0.3.0. That cannot be changed from here and is handled in the release notes.

### 2. One script that makes a Mac release

`scripts/release-macos.sh` **(call on the name)**, run from the repo root on an Apple Silicon Mac. In order, stopping at the first failure:

1. Refuse unless: this is macOS on arm64; the working tree is clean; `node scripts/check-version.mjs` passes. With `--draft`, also refuse unless `HEAD` carries the tag `v<version>`; without it, an untagged commit is built with a printed warning that this is a rehearsal **(call)**.
2. Make sure `crates/app/ffmpeg/` is there, building it with `scripts/build-ffmpeg-macos.sh` if not, and put its `bin` first on `PATH` so the tests use the ffmpeg that ships (as the workflow does).
3. `pnpm install --frozen-lockfile`, `pnpm typecheck`, `pnpm test`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
4. `pnpm tauri build --config crates/app/tauri.release.conf.json --bundles app,dmg`.
5. The checks the workflow makes on a Mac: `codesign --verify --deep --strict`, `hdiutil verify`, start the built app with `--tools-report` and run `scripts/check-tools-report.mjs` on what it wrote.
6. Copy the disk image to a folder outside the repo's tracked files (`target/release-out/v<version>/` **(call)**) with a `SHA256SUMS.txt` beside it, and print both paths and the checksum.

With `--draft`, it then creates a draft release for the tag from those two files, using `gh release create --draft --verify-tag` (so the tag must already be on GitHub), marked as a full release. The draft's text is `.github/release-notes.md` as it stands in the working tree, with the checksum line added by the script, since the checksum cannot be in the commit the file was built from. Without `--draft` it stops after step 6, which is how to rehearse.

Two more modes, both **(call)**, close the gap between tagging and the end of the hand check:

- `--notes` builds nothing. It replaces the text of the existing draft for `v<version>` with the current `.github/release-notes.md` plus the checksum of the file already attached to the draft. It is run from `main` after the hand check, when the notes say what was checked. It refuses if the release is already published.
- `--draft --replace` is for the fix loop: when a draft for the tag already exists, it deletes that draft and makes a new one from the new build. Without `--replace` an existing release for the tag is a refusal. A published release is never touched.

It does not bump the version, create or push a tag, or publish.

**What the tag holds (call).** The tag names the commit the published file was built from, and nothing later. The truthful "what was checked" wording is written after the check, so it lives in the release's own text and on `main`, not in the tagged tree; the README at `v0.3.0` will still read as written before the check. Tagging after the documents were finished would mean rebuilding, and the published file must be the checked file.

### 3. The workflow stops drafting

In `.github/workflows/release.yml` the `draft` job is removed, with its `contents: write` permission. A tag, a manual run, and a push that touches the release machinery still build and check all four systems and attach the installers to the run. That keeps the other systems provably buildable and leaves a way to make a later test build for them by hand (`gh run download`, then `gh release create --prerelease`), which the README already describes.

### 4. Release notes and documents

- `.github/release-notes.md` is rewritten for this release **(call: it is now the Mac release's notes, since nothing else reads it)**: what the app does in two lines; that this is the first release and is for Macs with Apple Silicon; what a person checked by hand, filled in from the hand check; the unsigned warning and the "Open Anyway" steps as they actually appear on this Mac's system; that Windows, Intel Mac and Linux have no file here and remain on the 0.2.0 test build, with a link to it, and that the "new version" notice in a 0.2.0 copy on those systems can be ignored; the checksum line.
- `README.md`: "Status", "Installers" and "Making a release" rewritten to match (which file is the release, which are test builds, the script, that a tag no longer drafts).
- `CLAUDE.md`: the opening paragraph and the release-workflow paragraph brought up to date.
- Each plan's "Not yet checked" list: items struck or reworded by what the hand check showed, with the date; items not covered stay.
- Version set to 0.3.0 in `crates/app/tauri.conf.json`, `package.json` and each crate's `Cargo.toml`.

### 5. The hand check

A checklist at `docs/release-checklist.md` **(call)**, written in general terms so it can be reused for every release and holds nothing about a real case. It is the plans' "Not yet checked" items that apply to an installed copy on a Mac, in the order a new user meets them:

1. **Getting it.** Download the disk image from the draft release in a browser, so the system treats it as a downloaded file. A locally built file skips the warning a stranger sees. Open it, drag to Applications, open the app, follow the "Open Anyway" steps; note the exact words the system shows.
2. **First run.** The question about checking for new versions; the setting; the list of cases; "Check playback on this computer…" and its report.
3. **A case.** New case, add the recordings, import to the end. Every video shows a picture (the file from the spike that showed none included), or gets a playback copy that does.
4. **Watching.** Play, pause, jump, speed, choice of whose sound; cameras stay in step by eye and ear; manual placement; clock time; the step-down options.
5. **Transcribing.** Model dialog and download; start, close the app part-way, reopen and carry on; transcript follows playback; search.
6. **Correcting.** Correct a line, put it back, split, join, speakers dialog, label several lines; make a transcript again and put set-aside work back.
7. **Flags.** Flag button and F key, flag from a line, the panel, marks on the timeline, jumping.
8. **Exports.** Each kind, as PDF, text and CSV. Read each for whether it says what it should: files and fingerprints, times as positions in named files, the machine-made statement, corrected-line marks. Open the PDFs in Preview and a browser, and print one page.
9. **Coming back.** Quit, reopen the case from the list: everything in place with no reprocessing.
10. **The notice.** After publishing: the installed 0.2.0-era copy, if one is to hand, or a 0.3.0 copy pointed at the live releases, behaves as section 1 says.

The owner does the looking. What I can do without the screen: run the script, the self-test's printed report, `--tools-report`, and read exports the owner makes from synthetic clips.

**What stops the release (call).** A finding blocks if it loses or corrupts a reviewer's work, states a wrong time, quote or fingerprint in an export, alters or moves a source, opens a connection it should not, or stops a person getting from the disk image to a finished export. Anything else is written into the README's status or a known-limits list and does not block. The owner decides borderline cases. A blocking fix means a new build and the affected checklist sections again on that build, since the published file must be the checked file.

### Order of work

1. Update check change with its tests.
2. Script, workflow change.
3. Version 0.3.0; documents and release notes drafted with the hand-check parts left open.
4. Rehearsal: run the script without `--draft` and fix what it shows.
5. Merge; the owner tags and pushes the tag; run the script with `--draft`.
6. Hand check on the file downloaded from the draft. Fixes loop back to step 5 with the tag moved by the owner and the script run with `--draft --replace`, or a 0.3.1 **(call: move the tag while nothing is published; a new number once anything is)**.
7. Fill in the release notes, README, `CLAUDE.md` and the plans from what was found, on `main`; run the script with `--notes`; the owner publishes.
8. Checklist item 10.

## Left to the builder

- How the kind of computer is represented in `update.rs` and where the app works it out.
- The script's internals and messages, within the steps above.
- Wording of the README, release notes and checklist, in the project's plain style.

## Open items for the project owner

- **The name.** The 2026-12-22 spec says a proper check (USPTO register, app stores) must happen before the first public release. The identifier `io.github.rylincoln.plainview` is already fixed in the two public test builds, but a full release is the point after which changing it costs users their settings. This is the owner's to do or to waive before publishing; nothing in this design depends on the answer unless the name changes.
- **Signing for the release after this one.**

## Changes after approval

- 2026-12-25: the owner waived the name check.
- 2026-12-25: at the owner's word the workflow no longer builds for Apple Silicon at all, since that disk image is made locally. Section 3's "all four systems" now reads Linux, Windows and Intel Macs.
- 2026-12-25: the owner chose to publish at once, as 0.3.1 (there is no 0.3.0), before the hand check of the installed copy. Goal 2 and the first anti-goal are set aside for this release; the release notes say what was and was not checked, and the checklist stays for the check that follows and for later releases. The script gained `--draft --built`.
