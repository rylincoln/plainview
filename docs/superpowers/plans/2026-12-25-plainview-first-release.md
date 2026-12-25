# First Release for Apple Silicon Macs Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Publish 0.3.0 as a full release holding one installer, the Apple Silicon disk image, built on the owner's Mac and used by hand as installed before it goes out.

**Architecture:** Three small changes make the split between "released on Apple Silicon" and "test build elsewhere" hold: the update check counts a release only if it has a file for this kind of computer, one script makes a Mac release locally, and the workflow stops drafting on a tag. The rest is documents and a hand check that the owner runs on the file downloaded from the draft.

**Tech Stack:** Rust (`crates/app`, ureq, serde_json), POSIX `sh`, GitHub Actions, `gh`, Tauri 2 bundler, pnpm.

**Spec:** `docs/superpowers/specs/2026-12-25-first-release-apple-silicon-design.md` (branch `first-release-apple-silicon`, commit 365cbc4). Read it and `CLAUDE.md` before any task.

## Global Constraints

- Version is exactly `0.3.0`; unsigned (ad-hoc, `"signingIdentity": "-"` stays).
- The published file is the checked file, byte for byte (same SHA-256). Never rebuild between check and publish.
- No real case material anywhere in the repo, commits, release notes or issues: no file names, people's names, transcript text, exports or screenshots from the owner's recordings. Findings are written in general terms.
- The script never bumps the version, creates or pushes a tag, or publishes. Only the owner pushes a tag or publishes a release; nobody else runs `git push --tags`, `git tag -f` or `gh release edit --draft=false`.
- The update check stays one request to the same address and sends nothing new.
- The name "Plainview" stays out of code, script messages and commit messages; use "the app". File-name endings such as `_aarch64.dmg` are fine.
- Conventional commits, no AI attribution, pnpm only, no licence headers.
- No full-screen captures. The self-test window stays on top for about 40 seconds: tell the owner before running it. Looking at the window is the owner's part.
- 0.2.0's release is not edited or removed.

## Review Focus

- A release whose `assets` entries lack a `name`, or whose `assets` is not a list: counts as having no file, never a panic (Task 1 test).
- File names in other letter case (`.appimage`, `-Setup.EXE`): matched without regard to case, since a hand-made release may differ (Task 1 test).
- An app built for a system the table does not list (for example Linux on ARM, FreeBSD): offered nothing, no error shown (Task 1 test for the `None` case).
- The script run with a dirty tree, on an Intel Mac, or with `--draft` when the tag is missing or already has a published release: refuses with one plain line and exit status 1 before building anything (Task 2 checks).
- `--notes` run when no draft exists or the draft has no disk image attached: refuses, changes nothing (Task 2 check).

---

### Task 1: The update check knows what a release holds

**Files:**
- Modify: `crates/app/src/update.rs` (`check`, `check_at`, new `Computer`)
- Modify: `crates/app/src/session.rs:836-847` (`check_update_at` gains a parameter)
- Test: `crates/app/tests/update.rs`

**Interfaces:**
- Produces, in `update.rs`:
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub enum Computer { MacArm, MacIntel, Windows, Linux }`
  - `impl Computer { pub fn this() -> Option<Computer>; pub fn takes(self, file: &str) -> bool }`
  - `pub fn check_at(api: &str, current: &str, agent: &str, releases: &str, computer: Option<Computer>) -> Result<Option<Update>, String>`
  - `check(repository, current, agent)` keeps its signature and passes `Computer::this()`.
- Produces, in `session.rs`: `check_update_at(&self, api, current, agent, releases, computer: Option<Computer>)`.

- [ ] **Step 1: Write the failing tests.** Change the test helper to `fn ask(server, current) -> ...` calling `check_at(..., Some(Computer::MacArm))`, add `fn ask_as(server, current, computer: Option<Computer>)`, and give every release in the existing tests' JSON that is meant to be offered `"assets": [{"name": "App_0.0.0_aarch64.dmg"}]`. Then add:

```rust
#[test]
fn each_computer_takes_only_its_own_files() {
    use Computer::*;
    for (computer, yes, no) in [
        (MacArm, "App_0.3.0_aarch64.dmg", "App_0.3.0_x64.dmg"),
        (MacIntel, "App_0.3.0_x64.dmg", "App_0.3.0_aarch64.dmg"),
        (Windows, "App_0.3.0_x64-setup.exe", "App_0.3.0_amd64.deb"),
        (Linux, "App_0.3.0_amd64.deb", "App_0.3.0_x64-setup.exe"),
    ] {
        assert!(computer.takes(yes), "{yes}");
        assert!(!computer.takes(no), "{no}");
        assert!(!computer.takes("SHA256SUMS.txt"));
    }
    assert!(Linux.takes("App-0.3.0-1.x86_64.rpm"));
    assert!(Linux.takes("App_0.3.0_amd64.appimage"));
    assert!(Windows.takes("App_0.3.0_x64-Setup.EXE"));
}

#[test]
fn a_release_without_a_file_for_this_computer_is_not_offered() {
    let server = serve("200 OK", r#"[
        {"tag_name": "v0.3.0", "assets": [{"name": "App_0.3.0_aarch64.dmg"}, {"name": "SHA256SUMS.txt"}]},
        {"tag_name": "v0.2.0", "prerelease": true, "assets": [
            {"name": "App_0.2.0_aarch64.dmg"}, {"name": "App_0.2.0_x64.dmg"},
            {"name": "App_0.2.0_x64-setup.exe"}, {"name": "App_0.2.0_amd64.deb"}]}
    ]"#);
    assert_eq!(ask_as(&server, "0.2.0", Some(Computer::MacArm)).unwrap().unwrap().version, "0.3.0");
    for other in [Computer::MacIntel, Computer::Windows, Computer::Linux] {
        assert_eq!(ask_as(&server, "0.2.0", Some(other)), Ok(None), "{other:?}");
        // An older release that has this computer's file is still offered.
        let update = ask_as(&server, "0.1.0", Some(other)).unwrap().unwrap();
        assert_eq!((update.version.as_str(), update.test), ("0.2.0", true));
    }
    assert_eq!(ask_as(&server, "0.1.0", None), Ok(None));
}

#[test]
fn a_release_with_no_files_or_odd_ones_is_never_offered() {
    for assets in ["", r#", "assets": []"#, r#", "assets": null"#, r#", "assets": "x""#,
                   r#", "assets": [{}, {"name": 7}, {"name": "notes.txt"}]"#] {
        let server = serve("200 OK", &format!(r#"[{{"tag_name": "v0.3.0"{assets}}}]"#));
        assert_eq!(ask(&server, "0.2.0"), Ok(None), "{assets}");
    }
}
```

- [ ] **Step 2: Run** `cargo test -p plainview-app --test update`. Expected: does not compile (`Computer` not found).

- [ ] **Step 3: Implement.** `takes` compares the lower-cased name's ending: MacArm `_aarch64.dmg`; MacIntel `_x64.dmg`; Windows `-setup.exe`; Linux any of `.deb`, `.rpm`, `.appimage`. `this()` answers from `cfg!(target_os)` and `cfg!(target_arch)`: macOS+aarch64, macOS+x86_64, windows, linux; anything else `None`. In `check_at`, add one filter before `max_by_key`: the release's `assets` is an array holding an entry whose `name` is a string that `computer` takes; `computer == None` offers nothing. Update the doc comments on `check_at` and the module header to say a release counts only if it has a file for this computer. Pass the new parameter through `Session::check_update_at`.

- [ ] **Step 4: Run** `cargo test -p plainview-app --test update && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check`. Expected: all pass, no warnings.

- [ ] **Step 5: Commit** `feat: tell of a new version only where it has a file for this computer`.

### Task 2: One script that makes a Mac release

**Files:**
- Create: `scripts/release-macos.sh` (executable, `#!/bin/sh`, `set -eu`)

**Interfaces:**
- Consumes: `scripts/check-version.mjs [tag]`, `scripts/build-ffmpeg-macos.sh`, `scripts/check-tools-report.mjs <file>`, `crates/app/tauri.release.conf.json`, `.github/release-notes.md`.
- Produces: `sh scripts/release-macos.sh [--draft [--replace] | --notes]`. Output folder `target/release-out/v<version>/` holding the `.dmg` and `SHA256SUMS.txt`.

Behaviour, in order, each failure one plain line on stderr and exit 1:

- [ ] **Step 1: Arguments and refusals.** Accept exactly: none, `--draft`, `--draft --replace`, `--notes`; anything else prints usage. Version comes from `node -p "require('./crates/app/tauri.conf.json').version"`. Refuse unless `uname -s` is `Darwin` and `uname -m` is `arm64`; unless `git status --porcelain` is empty; unless `node scripts/check-version.mjs` passes. With `--draft`: refuse unless `git tag --points-at HEAD` lists `v<version>`; if `gh release view v<version>` finds a release, refuse when it is published, refuse when it is a draft and `--replace` was not given. Without `--draft` and without the tag on `HEAD`, print "Rehearsal: this commit is not tagged v<version>." and carry on.

- [ ] **Step 2: Build and check** (not in `--notes` mode). Build ffmpeg with `sh scripts/build-ffmpeg-macos.sh` only if `crates/app/ffmpeg/bin/ffmpeg` is missing; put `crates/app/ffmpeg/bin` first on `PATH`. Then, in this order: `pnpm install --frozen-lockfile`, `pnpm typecheck`, `pnpm test`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm tauri build --config crates/app/tauri.release.conf.json --bundles app,dmg`. Then `codesign --verify --deep --strict` on `target/release/bundle/macos/*.app`, `hdiutil verify` on the disk image, start the app's program with `--tools-report "$(mktemp)"` (its exit status ignored, as the workflow does) and run `node scripts/check-tools-report.mjs` on that file. Remove any older `.dmg` from `target/release/bundle/dmg/` before building so exactly one is found after.

- [ ] **Step 3: Gather.** Empty and recreate `target/release-out/v<version>/`, copy the disk image in, write `SHA256SUMS.txt` there with `shasum -a 256` run inside that folder (so the line holds the bare file name), print both paths and the checksum line.

- [ ] **Step 4: `--draft`.** Text of the release is `.github/release-notes.md` followed by a blank line and the line `` SHA-256 of the disk image: `<checksum>` ``, written to a temporary file. With `--replace` and an existing draft: `gh release delete v<version> --yes` (no `--cleanup-tag`). Then `gh release create v<version> --draft --verify-tag --title v<version> --notes-file <temp> <dmg> <SHA256SUMS.txt>`. No `--prerelease`. Print the draft's address.

- [ ] **Step 5: `--notes`.** Refuse unless a draft for `v<version>` exists and is not published. Download its `SHA256SUMS.txt` with `gh release download v<version> --pattern SHA256SUMS.txt --dir <temp dir>`; refuse if it has no `.dmg` line. Build the text as in Step 4 from the working tree's notes and that checksum; `gh release edit v<version> --notes-file <temp>`. Builds nothing.

- [ ] **Step 6: Check the refusals without building.** Run each and expect exit 1 with one line: with an untracked file present; `sh scripts/release-macos.sh --bogus`; `--replace` alone; `--draft` on the untagged branch head; `--notes` (no draft exists). Run `sh -n scripts/release-macos.sh` and, if installed, `shellcheck scripts/release-macos.sh`: no findings.

- [ ] **Step 7: Commit** `feat: a script that makes the Apple Silicon release on a Mac`. (The full rehearsal run is Task 5, after the version is set.)

### Task 3: The workflow stops drafting

**Files:**
- Modify: `.github/workflows/release.yml`

- [ ] **Step 1:** Delete the whole `draft` job (from `draft:` to the end of the file). Rewrite the header comment to: a version tag, a run by hand, or a push that changes the release machinery builds and checks the installers on all four systems and attaches them to the run; no release is made here, the Apple Silicon release is made by `scripts/release-macos.sh` on a Mac. Leave the triggers, the `build` job and the top-level `permissions: contents: read` as they are.
- [ ] **Step 2: Verify.** `grep -n "contents: write\|gh release" .github/workflows/release.yml` prints nothing; `ruby -ryaml -e 'YAML.load_file(".github/workflows/release.yml")'` exits 0.
- [ ] **Step 3: Commit** `chore: the release workflow builds and checks installers but drafts no release`.

### Task 4: Version 0.3.0, the checklist, and documents drafted

**Files:**
- Modify: `crates/app/tauri.conf.json`, `package.json`, `crates/{core,speech,cli,app}/Cargo.toml`, `Cargo.lock`
- Create: `docs/release-checklist.md`
- Modify: `.github/release-notes.md`, `README.md` ("Status", "Installers", "Making a release", the update-check paragraph), `CLAUDE.md` (opening paragraph, release-workflow paragraph, Installers section)

- [ ] **Step 1: Version.** Set `0.3.0` in every place; `cargo check --workspace` to refresh `Cargo.lock`; `node scripts/check-version.mjs v0.3.0` exits 0.
- [ ] **Step 2: `docs/release-checklist.md`.** The spec's ten hand-check sections, in its order and with every item it names, as `- [ ]` lines, each phrased as something to do and what to see. Open with three lines: check the file downloaded from the draft release in a browser, not the local build; use your own recordings and keep everything about them out of the repo; what stops a release, copied from the spec's "What stops the release".
- [ ] **Step 3: `.github/release-notes.md`** rewritten per the spec's section 4, with exactly two placeholders left for after the hand check, each on its own line and findable by `grep -n "TO FILL" .github/release-notes.md`: the "what a person checked by hand" paragraph, and the exact words macOS shows for the unsigned-app warning. The line about other systems links `https://github.com/rylincoln/plainview/releases/tag/v0.2.0` and says the "new version" notice in a 0.2.0 copy on Windows, an Intel Mac or Linux can be ignored. No checksum line (the script adds it).
- [ ] **Step 4: README and CLAUDE.md.** README "Status": 0.3.0 is the first release, for Macs with Apple Silicon; other systems have the 0.2.0 test build, unconfirmed. "Installers": which file is the release and which are test builds; the unsigned warnings kept. "Making a release": set the version; rehearse with `sh scripts/release-macos.sh`; tag and push; `--draft`; download the draft's file and work through `docs/release-checklist.md`; fill in the notes; `--notes`; publish; a blocking fix before publishing moves the tag and uses `--draft --replace`, after publishing it is a new number. Say a tag no longer drafts a release and how a test build for other systems is made by hand from a workflow run (`gh run download`, `gh release create --prerelease`). Update the update-check paragraph: it tells you only of a version that has a file for your kind of computer. CLAUDE.md the same facts in its own terse style. Statements about what has been checked by hand stay as they are until Task 7.
- [ ] **Step 5: Verify.** `pnpm typecheck && pnpm test`, `cargo test --workspace`, `node scripts/check-version.mjs v0.3.0`: all pass.
- [ ] **Step 6: Commit** `chore: version 0.3.0` (version files and lock) then `docs: the Apple Silicon release, its checklist and how it is made`.

### Task 5: Rehearsal

- [ ] **Step 1:** Tell the owner the build takes several minutes and opens no window. Run `sh scripts/release-macos.sh` on the branch head. Expected: the rehearsal warning, every check passing, and `target/release-out/v0.3.0/` holding one `_aarch64.dmg` and `SHA256SUMS.txt`.
- [ ] **Step 2:** `cd target/release-out/v0.3.0 && shasum -a 256 -c SHA256SUMS.txt` prints `OK`. `git status --short` is empty (the output folder is under ignored `target/`).
- [ ] **Step 3:** Fix what the run showed, re-run until clean, commit fixes as `fix:`. Push the branch and confirm `ci` and the `release` workflow's four builds pass on it (`gh run list --branch first-release-apple-silicon`); the workflow now ends with no draft job.

### Task 6: Tag, draft, hand check (owner's steps marked)

- [ ] **Step 1 (owner):** Do or waive the name check from the 2026-12-22 spec. Merge the branch to `main`.
- [ ] **Step 2 (owner):** `git tag v0.3.0` on that commit and push the tag.
- [ ] **Step 3:** On that commit, `sh scripts/release-macos.sh --draft`. Expected: a draft release `v0.3.0`, not marked pre-release, with the disk image and `SHA256SUMS.txt`.
- [ ] **Step 4 (owner):** Download the disk image from the draft in a browser and work through `docs/release-checklist.md` sections 1 to 9 with your own recordings. Report findings in general terms.
- [ ] **Step 5:** Sort each finding by the spec's "What stops the release". For a blocking one: fix with a failing test first where code is at fault, commit, the owner moves the tag, run `--draft --replace`, and the owner repeats the affected sections on the new download. Non-blocking ones go to the known limits in Task 7.

### Task 7: Truthful documents, notes, publish

**Files:**
- Modify: `.github/release-notes.md`, `README.md`, `CLAUDE.md`, the "Not yet checked" sections of `docs/superpowers/plans/2026-12-22-plainview-app-shell-viewer.md`, `...-transcription.md`, `2026-12-23-plainview-transcript-editing.md`, `...-flags-exports.md`, `...-installers.md`

- [ ] **Step 1:** Fill the two placeholders in the release notes from what the owner reported; `grep -c "TO FILL" .github/release-notes.md` prints 0. Update README "Status" and CLAUDE.md's opening paragraph to say what was checked by hand on an installed copy on Apple Silicon, and list non-blocking findings as known limits.
- [ ] **Step 2:** In each plan's "Not yet checked" list, strike or reword only the items the hand check covered, with the date and "installed 0.3.0, Apple Silicon"; leave Windows, Linux, `.rpm` and signing items standing.
- [ ] **Step 3:** Commit on `main` as `docs: what was checked by hand for 0.3.0` (the tag does not move). Run `sh scripts/release-macos.sh --notes`; `gh release view v0.3.0 --json body,isDraft,isPrerelease,assets` shows the filled-in text ending in the checksum line, `isDraft` true, `isPrerelease` false, two files.
- [ ] **Step 4:** `gh release download v0.3.0 --pattern '*.dmg' --dir <scratch>` and compare its SHA-256 with `target/release-out/v0.3.0/SHA256SUMS.txt`: identical.
- [ ] **Step 5 (owner):** Publish the draft.
- [ ] **Step 6 (owner, checklist section 10):** With the check for new versions allowed, the installed 0.3.0 shows no notice. From source at the 0.2.0 tag on this Mac (`pnpm tauri dev`), the notice names 0.3.0. Strike "The update check has never met a real release" in the installers plan and commit `docs: the update check has met a real release`.
