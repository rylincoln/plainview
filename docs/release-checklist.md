# Checking a release by hand

Work through this before a release for Macs with Apple Silicon is published.
README, "Making a release", says where it fits.

- Check the file downloaded from the draft release in a browser, not the one
  the build left on this computer. Only a downloaded file gets the warning a
  stranger sees, and the file that is published must be the file that was
  checked.
- Use recordings of your own. Nothing about them goes in this repository, a
  commit, the release notes or an issue: no file names, no people's names, no
  transcript text, no exports, no pictures of the window. Write findings in
  general terms ("a 704x480 file showed no picture").
- A finding stops the release if it loses or damages a reviewer's work, puts a
  wrong time, quote or fingerprint in an export, changes or moves a video,
  uses the internet when it should not, or stops a person getting from the
  disk image to a finished export. Anything else is written down as a known
  limit and does not stop it. A fix means a new build, and the sections it
  touches are done again on that build.

## 1. Getting it

- [ ] Download the disk image from the draft release in a browser.
- [ ] Its SHA-256 (`shasum -a 256 <file>`) is the one in the release notes.
- [ ] Open the disk image and drag the app to Applications.
- [ ] Open the app. Write down the exact words of the warning macOS shows.
- [ ] Follow the steps in the release notes to open it anyway. They match what
      the system shows, and the app opens.

## 2. First run

- [ ] The app asks whether it may check for new versions, and the question
      says plainly what is sent.
- [ ] The answer shows under Settings and can be changed there.
- [ ] The list of cases is shown, empty.
- [ ] "Check playback on this computer…" runs for about half a minute and
      gives a report. Keep the window in view while it runs.

## 3. A case

- [ ] Make a new case in a folder of its own and add the recordings.
- [ ] Import runs to the end, and what it is doing is clear while it runs.
- [ ] Every video shows a picture, or was given a playback copy that does.
- [ ] The videos themselves are unchanged: same size, same date, same place.

## 4. Watching

- [ ] Play, pause, jump and change speed. The cameras stay in step by eye and
      by ear.
- [ ] Choose whose sound to hear, and change it while playing.
- [ ] Place one camera by hand, then put it back.
- [ ] Set the clock time from a frame that shows one, then clear it.
- [ ] Try each of the options for a computer that cannot keep up.

## 5. Transcribing

- [ ] The model dialog says how large each model is. Download one; the
      progress shows and it finishes.
- [ ] Start transcribing. Lines appear while it runs and the case can still
      be used.
- [ ] Quit the app part-way. Open it again: transcribing carries on from
      where it stopped, and nothing done is lost.
- [ ] The transcript follows playback, and picking a line jumps to it.
- [ ] Search finds a word you know was said.

## 6. Correcting

- [ ] Correct a line. It is marked as corrected and shows the model's words
      when picked.
- [ ] Put that line back to what the model heard.
- [ ] Split a line where a second person starts talking, and join a line to
      the next.
- [ ] Add speakers in the speakers dialog, label one line, then several
      lines at once.
- [ ] Make a transcript again. The corrections are set aside, not lost; the
      panel offers to put them back and shows which lines will and will not
      go back before it changes anything.

## 7. Flags

- [ ] Flag a moment with the Flag button, and another with the F key, and
      write a note on each.
- [ ] Flag a transcript line; the flag keeps the line as a quote.
- [ ] The flags are listed in the panel and marked on the timeline.
- [ ] Picking a flag jumps to its moment.

## 8. Exports

- [ ] Export one video's transcript, the transcript of all videos, and the
      flags, each as PDF and as text, and the flags also as CSV.
- [ ] Read each one. It names every original video with its fingerprint,
      gives every time as a position in a named file, says the transcript
      was made by a machine, and marks the lines you corrected. Check two or
      three times and quotes against the recording itself.
- [ ] Open each PDF in Preview and in a browser.
- [ ] Print one page of a PDF.
- [ ] The CSV opens as a table in a spreadsheet program.

## 9. Coming back

- [ ] Quit the app and open it again. The case is in the list.
- [ ] Opening it goes straight to the videos, with every correction, label
      and flag in place and nothing processed again.

## 10. The notice, after publishing

- [ ] The installed app, with the check for new versions allowed, shows no
      notice: it is the newest version.
- [ ] A copy of the version before this one, on this Mac, is told that this
      version is out.
