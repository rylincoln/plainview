// Puts the ffmpeg and ffprobe that go inside the Windows and Linux installers
// into crates/app/ffmpeg. Only release builds need it: run from source, the
// app uses the ffmpeg installed on the computer.
//
// The builds are the LGPL ones of the BtbN/FFmpeg-Builds project, pinned by
// address and SHA-256. To move to a newer one, change BUILD and the two
// entries of ARCHIVES, taking the checksums from that project's release page.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "autobuild-2026-11-30-12-45";
const COMMIT = "945159fc5ba05803b630b64bfe62ace6d50b85ad";
const NAME = "ffmpeg-n8.1.3-1018-g945159fc5b";
const ARCHIVES = {
  "linux-x64": {
    file: `${NAME}-linux64-lgpl-shared-8.1.tar.xz`,
    sha256: "179ac9ed630bb93420b17fd21a4c790cf32e10e6a171ea40decff096d103f727",
  },
  "win32-x64": {
    file: `${NAME}-win64-lgpl-shared-8.1.zip`,
    sha256: "ee25bbe9f737686b2184ff119cada3f3db3371e73d9a5839c63feaee84537d4e",
  },
};
// The LGPL version 3 is written as additions to the GPL version 3, so both
// texts go with the programs. The builds carry only the first.
const GPL = {
  url: `https://raw.githubusercontent.com/FFmpeg/FFmpeg/${COMMIT}/COPYING.GPLv3`,
  sha256: "8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903",
};

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const out = path.join(root, "crates", "app", "ffmpeg");

async function download(url, sha256) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} answered with status ${response.status}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  const found = createHash("sha256").update(bytes).digest("hex");
  if (found !== sha256) throw new Error(`${url} is not the file expected (SHA-256 ${found})`);
  return bytes;
}

const key = `${process.platform}-${process.arch}`;
const archive = ARCHIVES[key];
if (!archive) {
  console.error(`No ffmpeg build is pinned for ${key}. On macOS use scripts/build-ffmpeg-macos.sh.`);
  process.exit(1);
}

const work = fs.mkdtempSync(path.join(os.tmpdir(), "ffmpeg-"));
try {
  const packed = path.join(work, archive.file);
  const url = `https://github.com/BtbN/FFmpeg-Builds/releases/download/${BUILD}/${archive.file}`;
  console.log(`Fetching ${url}`);
  fs.writeFileSync(packed, await download(url, archive.sha256));
  const gpl = await download(GPL.url, GPL.sha256);

  // Windows' own tar reads zip files; the one that comes with Git does not.
  const tar =
    process.platform === "win32"
      ? path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe")
      : "tar";
  const unpacked = path.join(work, "unpacked");
  fs.mkdirSync(unpacked);
  execFileSync(tar, ["-xf", packed, "-C", unpacked, "--strip-components=1"], { stdio: "inherit" });

  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(path.join(out, "bin"), { recursive: true });
  // Copying follows links, so each library lands once, under the name the
  // programs ask for.
  const keep = (dir, wanted) => {
    for (const name of fs.readdirSync(path.join(unpacked, dir))) {
      if (!wanted(name)) continue;
      fs.mkdirSync(path.join(out, dir), { recursive: true });
      fs.copyFileSync(path.join(unpacked, dir, name), path.join(out, dir, name));
      fs.chmodSync(path.join(out, dir, name), 0o755);
    }
  };
  if (process.platform === "win32") {
    keep("bin", (name) => ["ffmpeg.exe", "ffprobe.exe"].includes(name) || name.endsWith(".dll"));
  } else {
    keep("bin", (name) => ["ffmpeg", "ffprobe"].includes(name));
    keep("lib", (name) => /^lib[a-z]+\.so\.\d+$/.test(name));
  }
  fs.copyFileSync(path.join(unpacked, "LICENSE.txt"), path.join(out, "COPYING.LGPLv3.txt"));
  fs.writeFileSync(path.join(out, "COPYING.GPLv3.txt"), gpl);
  fs.writeFileSync(
    path.join(out, "README.txt"),
    [
      "ffmpeg and ffprobe, from the FFmpeg project (https://ffmpeg.org).",
      "",
      "They are separate programs that this app runs to read videos. They are",
      "licensed under the GNU Lesser General Public License, version 3 or later;",
      "see COPYING.LGPLv3.txt and COPYING.GPLv3.txt beside this file.",
      "",
      `Source: https://github.com/FFmpeg/FFmpeg at commit ${COMMIT}`,
      `Built by: https://github.com/BtbN/FFmpeg-Builds, release ${BUILD},`,
      `file ${archive.file}, unchanged. The sources of the libraries built`,
      "into it are named by that project's build scripts at the same release.",
      "",
    ].join("\n"),
  );
  console.log(`ffmpeg is in ${out}`);
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}
