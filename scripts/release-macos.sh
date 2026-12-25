#!/bin/sh
# Makes the release for Macs with Apple Silicon, on such a Mac: tests, builds
# and checks the disk image, and gathers it with its checksum in
# target/release-out/v<version>/.
#
#   sh scripts/release-macos.sh                    a rehearsal; needs no tag
#   sh scripts/release-macos.sh --draft            then leaves a draft release
#   sh scripts/release-macos.sh --draft --replace  the same, in place of an
#                                                  earlier draft for this tag
#   sh scripts/release-macos.sh --notes            builds nothing; gives the
#                                                  draft the release notes as
#                                                  they read now
#
# It never sets the version, makes or pushes a tag, or publishes: those are
# for a person. The file that is published is the one a draft was made from,
# so that what people download is what was tried by hand.
set -eu

usage() {
  echo "usage: sh scripts/release-macos.sh [--draft [--replace] | --notes]" >&2
  exit 1
}
stop() {
  echo "$1" >&2
  exit 1
}

draft=no replace=no notes=no
for arg in "$@"; do
  case "$arg" in
    --draft) draft=yes ;;
    --replace) replace=yes ;;
    --notes) notes=yes ;;
    *) usage ;;
  esac
done
if [ "$replace" = yes ] && [ "$draft" = no ]; then usage; fi
if [ "$notes" = yes ] && [ "$draft" = yes ]; then usage; fi

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
  stop "This makes the release for Macs with Apple Silicon and must be run on one."
fi
if [ -n "$(git status --porcelain)" ]; then
  stop "There are changes that are not committed; a release is made from a commit."
fi
node scripts/check-version.mjs || stop "The places the version is written do not agree."
version=$(node -p "require('./crates/app/tauri.conf.json').version")
tag="v$version"
out="$root/target/release-out/$tag"
notes_file="$root/.github/release-notes.md"

# What GitHub has for this tag: "none", "draft" or "published".
released() {
  if ! state=$(gh release view "$tag" --json isDraft --jq .isDraft 2>/dev/null); then
    echo none
  elif [ "$state" = true ]; then
    echo draft
  else
    echo published
  fi
}

# The release's text: the notes as they read now, then the checksum in $1.
text_with() {
  text=$(mktemp)
  cat "$notes_file" > "$text"
  printf '\nSHA-256 of the disk image: `%s`\n' "$1" >> "$text"
  echo "$text"
}

if [ "$notes" = yes ]; then
  case "$(released)" in
    none) stop "There is no draft release for $tag to give notes to." ;;
    published) stop "The release $tag is published; this changes only a draft." ;;
  esac
  got=$(mktemp -d)
  gh release download "$tag" --pattern SHA256SUMS.txt --dir "$got" 2>/dev/null ||
    stop "The draft for $tag has no SHA256SUMS.txt."
  sum=$(awk '/\.dmg$/ { print $1; exit }' "$got/SHA256SUMS.txt")
  [ -n "$sum" ] || stop "The draft's SHA256SUMS.txt names no disk image."
  gh release edit "$tag" --notes-file "$(text_with "$sum")"
  echo "The draft for $tag now has the notes from .github/release-notes.md."
  exit 0
fi

if [ "$draft" = yes ]; then
  git tag --points-at HEAD | grep -qx "$tag" ||
    stop "This commit is not tagged $tag; a draft is made only from the tagged commit."
  case "$(released)" in
    published) stop "The release $tag is already published." ;;
    draft)
      [ "$replace" = yes ] ||
        stop "There is already a draft for $tag; add --replace to make it again."
      ;;
  esac
elif ! git tag --points-at HEAD | grep -qx "$tag"; then
  echo "Rehearsal: this commit is not tagged $tag."
fi

if [ ! -x crates/app/ffmpeg/bin/ffmpeg ] || [ ! -x crates/app/ffmpeg/bin/ffprobe ]; then
  sh scripts/build-ffmpeg-macos.sh
fi
# The tests then run with the very ffmpeg that goes into the disk image.
PATH="$root/crates/app/ffmpeg/bin:$PATH"
export PATH

pnpm install --frozen-lockfile
pnpm typecheck
pnpm test
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

bundle="$root/target/release/bundle"
rm -f "$bundle"/dmg/*.dmg
pnpm tauri build --config crates/app/tauri.release.conf.json --bundles app,dmg

app=$(ls -d "$bundle"/macos/*.app)
dmg=$(ls "$bundle"/dmg/*_aarch64.dmg)
codesign --verify --deep --strict --verbose=2 "$app"
hdiutil verify "$dmg"
report=$(mktemp)
"$app"/Contents/MacOS/* --tools-report "$report" || true
node scripts/check-tools-report.mjs "$report"

rm -rf "$out"
mkdir -p "$out"
cp "$dmg" "$out/"
name=$(basename "$dmg")
(cd "$out" && shasum -a 256 "$name" > SHA256SUMS.txt)
sum=$(awk '{ print $1; exit }' "$out/SHA256SUMS.txt")
echo "$out/$name"
echo "$out/SHA256SUMS.txt"
cat "$out/SHA256SUMS.txt"

if [ "$draft" = no ]; then exit 0; fi

if [ "$(released)" = draft ]; then
  gh release delete "$tag" --yes
fi
gh release create "$tag" --draft --verify-tag --title "$tag" \
  --notes-file "$(text_with "$sum")" "$out/$name" "$out/SHA256SUMS.txt"
