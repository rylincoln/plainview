# Plan 6: installers and release automation

Goal: a version tag makes installers for Windows, macOS and Linux on GitHub Actions, with ffmpeg inside them, and gathers them in a draft release for the owner to publish. The app can tell the user that a newer version exists, if they say it may ask.

Spec: `docs/superpowers/specs/2026-12-22-footage-review-desktop-app-design.md`, section "Distribution" and the anti-goal "Sending data out".

## Standing before it starts

Plan 3 settled that the stage 2 on-screen acceptance would be closed before this plan. It is still open, and the owner has said to go on. So everything here is built and checked as far as machines can check it, **no tag is pushed and nothing is published by this plan**, and the release notes label every installer as not yet tried by a person.

## Constraints that bind every task

- The second and last use of the network: asking GitHub for the latest release, in `crates/app/src/update.rs`, only after the user has said yes. Nothing is sent but the request itself, and nothing is installed.
- The bundled ffmpeg is an LGPL build; its licence travels with it.
- Development and CI builds must not need the bundled ffmpeg: `cargo test` and `pnpm tauri build --no-bundle` work as before.
- The product name stays where it is allowed; the repository address comes from the crate's `repository` field.
- Installers are unsigned; signing is switched on by adding secrets, with no change to the workflow.

## Decisions

- **ffmpeg on Windows and Linux** comes from the BtbN/FFmpeg-Builds project's LGPL builds of the 8.1 release branch, pinned to the month-end build `autobuild-2026-11-30-12-45` by URL and SHA-256. Month-end builds are kept for about two years; the pin is two lines to refresh. These builds are large (ffmpeg and ffprobe together add roughly 100 MB to an installer). Building a small one from source on Windows is the way to shrink it later.
- **ffmpeg on macOS** is built from the official 8.1.4 source archive (pinned by SHA-256) in the workflow, with no outside libraries and so under the LGPL, using the system's own H.264 and AAC encoders. There is no well-known LGPL build to download for macOS.
- **ffmpeg travels as a resource**, in `ffmpeg/` under the app's resource folder, not as a "sidecar": a sidecar in a `.deb` would be installed as `/usr/bin/ffmpeg` and collide with the system's own.
- **Where ffmpeg is looked for:** the folder chosen in Settings, then the bundled one, then `PATH`.
- **Release settings live in `crates/app/tauri.release.conf.json`**, merged over the base file only by the release workflow.
- **Update check asks first.** On first start the list of cases shows a question; until it is answered nothing is asked of GitHub. The answer is kept in settings and can be changed there.
- **macOS builds are signed "ad hoc"** (identity `-`), which Apple Silicon requires of anything it runs. That is not a developer signature: Gatekeeper still warns.
- **A tag makes a draft release.** Publishing it stays a person's act.

## Tasks, in order

1. **Bundled ffmpeg is found.** `Tools::locate_in(dirs)`; the session takes the bundled folder; the app gives it `<resources>/ffmpeg` when that exists. Tests: order of search; a missing bundled folder changes nothing.
2. **Update check.** `update.rs`: `newer(current, tag)`, `check_at(api_url, ...)` against a server on this computer in tests; settings `check_updates`; commands; the question, the notice and the setting in the window. Tests: version order; a draft of odd answers (no tag, not JSON, a 404, an older tag, a tag with a suffix); nothing is asked while the setting is unanswered or off.
3. **Fetching and building ffmpeg.** `scripts/fetch-ffmpeg.mjs` (Windows, Linux: download, check, unpack) and `scripts/build-ffmpeg-macos.sh`; both leave `ffmpeg`, `ffprobe` and the licence in `crates/app/ffmpeg/`, which git ignores.
4. **Release workflow.** `.github/workflows/release.yml`, on a `v*` tag and by hand. Per system: fetch or build ffmpeg, run the whole test suite with that ffmpeg first on `PATH`, build the installers, upload them. On a tag: check the tag matches the app's version, then create a draft release with the installers and notes. By hand: installers as workflow artifacts only.
5. **Run it by hand** on the branch until all four machines pass; record sizes.
6. **Docs**: README (installing, the warnings each system shows, what is bundled, how to cut a release, how to turn signing on), `THIRD-PARTY.md`, `CLAUDE.md`, amendments here.

## Not in this plan

- Pushing a tag or publishing a release.
- Code signing certificates.
- Trying an installer on a real Windows or Linux computer.

## Amendments made during execution

These override the text above.

- **A tag no longer drafts a release** (2026-12-25). The release is one disk image for Macs with Apple Silicon, made on such a Mac by `scripts/release-macos.sh`; the workflow builds and checks the installers for Linux, Windows and Intel Macs and attaches them to the run, and makes no release. See `docs/superpowers/plans/2026-12-25-plainview-first-release.md`.
- **The bundled folder is `ffmpeg/bin`**, with the licence texts and a `README.txt` naming the source beside it.
- **Windows bundles the build with shared libraries** (smaller); **Linux bundles the one where each program is one file.** The AppImage tool follows every library it finds and could not work out how ffmpeg's shared ones find each other. That makes the Linux installers large.
- **The macOS ffmpeg is built without network support**, and its playback copies may use the system's software encoder: a Mac with no hardware encoder to offer, such as GitHub's Intel one, could otherwise make none.
- **An `.rpm` is built too**, as the spec lists.
- **The release workflow also runs on a push that changes it, `scripts/` or the two settings files**, since a workflow can only be started by hand once it is on the main branch.
- **`--tools-report <file>`** was added to the app: it writes which ffmpeg and ffprobe it would use and quits. The workflow installs each installer (or unpacks it), starts the app that way and runs the programs it names.
- **Signing is not "switched on by adding secrets" in full.** The macOS signing variables are passed through when secrets of those names exist; that has never been tried, and the two ffmpeg programs inside the app will probably need signing for Apple to notarize it. Windows signing is not wired.
- **The update notice shows the address of the releases page as text to copy**, not a link: opening a browser would need another plugin and permission.
- **The workflows' actions were moved to the versions that run on Node 24.**

### Checked

- macOS, by hand at a terminal: the ffmpeg built by the script passes the whole Rust test suite; the app bundle made with the release settings is validly signed ad hoc and finds the ffmpeg inside it.
- GitHub Actions, run 51321075712: on Linux, Windows, an Intel Mac and an Apple Silicon Mac the test suite passed with the bundled ffmpeg, the installers were built, and each installed or unpacked app found and ran its own ffmpeg. The `.rpm` was only checked for holding the two programs.
- Sizes: Windows setup 53 MB; `.deb` and `.rpm` 128 MB each; AppImage 195 MB; Intel Mac disk image 28 MB; Apple Silicon disk image 24 MB.

### Not yet checked

- No installer has been run by a person on any system, and no installed app has been used: playback, transcription and the save dialog in an installed app are untried.
- The `.rpm` has not been installed anywhere.
- No tag has been pushed, so the job that drafts a release has never run.
- The update check has never met a real release; its tests use a server on the same computer.
- The question about checking for new versions, the notice and the setting have not been looked at on screen.
- Signing of any kind.
