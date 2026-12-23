// Reads what an installed app wrote when started with --tools-report, and
// checks that the ffmpeg and ffprobe it would use are the ones that came in
// its installer and that both run.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const report = fs.readFileSync(process.argv[2], "utf8").trim();
const programs = report.split(/\r?\n/);
if (report.startsWith("error") || programs.length !== 2) {
  console.error(`The app found no ffmpeg: ${report}`);
  process.exit(1);
}
// The copy this build was made from is on PATH; finding that one would mean
// the installed one was not seen.
const fetched = path.join("crates", "app", "ffmpeg");
for (const program of programs) {
  if (program.includes(fetched) || !program.includes(path.join("ffmpeg", "bin"))) {
    console.error(`The app would use ${program}, which did not come in its installer.`);
    process.exit(1);
  }
  const version = execFileSync(program, ["-version"], { encoding: "utf8" }).split(/\r?\n/)[0];
  console.log(`${program}\n  ${version}`);
}
