A desktop app for reviewing video recordings of one event from several cameras: it puts them on one timeline lined up by their sound, plays them in step, transcribes what is said, and exports transcripts and flagged moments. Everything runs on your own computer, and none of your videos, sound or transcripts is ever sent anywhere.

**This is the first release, and it is for Macs with Apple Silicon** (an M1 or later). Download the file ending in `_aarch64.dmg`, open it, and drag the app to Applications.

**What has and has not been checked.** The disk image was built on a Mac with Apple Silicon after the whole test suite passed there, and the app inside it was started once to confirm that it finds its own ffmpeg. The app has been used on such a Mac run from its source, and lining up, transcribing and exporting have been run on real recordings from the command line. Nobody had yet installed this disk image and worked through a whole case in it when this was published, so please report what you find.

**The app is not signed**, because signing needs a paid certificate the project does not have. So macOS refuses it the first time you open it. Open System Settings, go to Privacy & Security, and choose "Open Anyway".

**Windows, Linux and Macs with an Intel processor** have no file here. Nobody has yet tried the app on them, so they stay on the 0.2.0 test build, further down the releases page, which has installers for all of them. If a 0.2.0 copy on one of those systems tells you a newer version is out, there is nothing here for it and the notice can be ignored. Reports of what works there are the most useful thing you can send.

**New since 0.2.0**

- The app tells you about a new version only when that version has a file for your kind of computer.

ffmpeg comes inside the app; see `THIRD-PARTY.md` in it for the licence and source. `SHA256SUMS.txt` lists the checksum of the disk image, to check that a download is whole.
