**An early test build.** These installers were made and checked by machine: the test suite passed on each system and each installed app found the ffmpeg inside it. Nobody has yet used them by hand, so please report what you find.

| Your computer | File to download |
| --- | --- |
| Windows 10 or 11, 64-bit | the file ending in `-setup.exe` |
| Mac with Apple Silicon | the file ending in `_aarch64.dmg` |
| Mac with an Intel processor | the file ending in `_x64.dmg` |
| Linux, Debian or Ubuntu 22.04 and later | the file ending in `.deb` |
| Linux, Fedora | the file ending in `.rpm` |
| Other Linux | the file ending in `.AppImage` |

**The installers are not signed**, so your system will warn you before it runs them:

- **Windows:** "Windows protected your PC". Choose "More info", then "Run anyway".
- **macOS:** the first time you open the app it is refused. Open System Settings, go to Privacy & Security, and choose "Open Anyway".
- **Linux:** make the AppImage runnable first (`chmod +x`).

`SHA256SUMS.txt` lists the checksum of every file, to check that a download is whole.

Everything runs on your own computer. ffmpeg comes inside the installer; see `THIRD-PARTY.md` in the installed app for its licence and source.
