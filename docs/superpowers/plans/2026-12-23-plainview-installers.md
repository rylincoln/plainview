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
