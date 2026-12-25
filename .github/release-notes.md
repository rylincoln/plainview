A desktop app for reviewing video recordings of one event from several cameras: it puts them on one timeline lined up by their sound, plays them in step, transcribes what is said, and exports transcripts and flagged moments. Everything runs on your own computer, and none of your videos, sound or transcripts is ever sent anywhere.

**This is the first release, and it is for Macs with Apple Silicon** (an M1 or later). Download the file ending in `_aarch64.dmg`, open it, and drag the app to Applications.

**What a person checked.** TO FILL: what was done by hand in the installed app before this was published, and what is known not to work.

**The app is not signed**, because signing needs a paid certificate the project does not have. So macOS refuses it the first time you open it. TO FILL: the exact words macOS shows, and the steps to open it anyway.

**Windows, Linux and Macs with an Intel processor** have no file here. Nobody has yet tried the app on them, so they stay on the [0.2.0 test build](https://github.com/rylincoln/plainview/releases/tag/v0.2.0), which has installers for all of them. If a 0.2.0 copy on one of those systems tells you version 0.3.0 is out, there is nothing here for it and the notice can be ignored. Reports of what works there are the most useful thing you can send.

**New since 0.2.0**

- The app tells you about a new version only when that version has a file for your kind of computer.

ffmpeg comes inside the app; see `THIRD-PARTY.md` in it for the licence and source. `SHA256SUMS.txt` lists the checksum of the disk image, to check that a download is whole.
