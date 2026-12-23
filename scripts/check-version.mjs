// Checks that every place the app's version is written agrees, and, given a
// tag such as v1.2.3, that the tag names that version.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const read = (file) => fs.readFileSync(path.join(root, file), "utf8");

const places = {
  "crates/app/tauri.conf.json": JSON.parse(read("crates/app/tauri.conf.json")).version,
  "package.json": JSON.parse(read("package.json")).version,
};
for (const crate of fs.readdirSync(path.join(root, "crates"))) {
  const file = `crates/${crate}/Cargo.toml`;
  places[file] = /^version\s*=\s*"([^"]+)"/m.exec(read(file))?.[1];
}

const version = places["crates/app/tauri.conf.json"];
let ok = /^\d+\.\d+\.\d+$/.test(version ?? "");
if (!ok) console.error(`The version "${version}" is not three numbers.`);
for (const [file, found] of Object.entries(places)) {
  if (found !== version) {
    console.error(`${file} says ${found}, but crates/app/tauri.conf.json says ${version}.`);
    ok = false;
  }
}
const tag = process.argv[2];
if (tag && tag !== `v${version}`) {
  console.error(`The tag is ${tag}, but the version is ${version}: the tag should be v${version}.`);
  ok = false;
}
if (!ok) process.exit(1);
console.log(`Version ${version}${tag ? `, tag ${tag}` : ""}`);
