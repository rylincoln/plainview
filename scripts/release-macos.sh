#!/bin/sh
# Makes the release for Macs with Apple Silicon, on such a Mac: tests, builds
# and checks the disk image, and gathers it with its checksum in
# target/release-out/v<version>/.
#
#   sh scripts/release-macos.sh                    a rehearsal; needs no tag
#   sh scripts/release-macos.sh --draft            then leaves a draft release
#   sh scripts/release-macos.sh --draft --replace  the same, in place of an
#                                                  earlier draft for this tag
#   sh scripts/release-macos.sh --draft --built    makes the draft from the
#                                                  file a run without --built
#                                                  already made of this commit
#   sh scripts/release-macos.sh --notes            builds nothing; gives the
#                                                  draft the release notes as
#                                                  they read now
#
# It never sets the version, makes or pushes a tag, or publishes: those are
# for a person. The file that is published is the one a draft was made from,
# so that what people download is what was tried by hand.
set -eu

usage() {
  echo "usage: sh scripts/release-macos.sh [--draft [--replace] [--built] | --notes]" >&2
  exit 1
}
stop() {
  echo "$1" >&2
  exit 1
}

draft=no replace=no notes=no built=no
for arg in "$@"; do
  case "$arg" in
    --draft) draft=yes ;;
    --replace) replace=yes ;;
    --notes) notes=yes ;;
    --built) built=yes ;;
    *) usage ;;
  esac
done
if [ "$replace" = yes ] && [ "$draft" = no ]; then usage; fi
if [ "$built" = yes ] && [ "$draft" = no ]; then usage; fi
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
# Scratch files go here and are cleared away however this ends.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# What GitHub has for this tag: "none", "draft" or "published", or "unknown"
# when it could not be asked. Only a plain answer that there is no such
# release counts as none, so a lost connection is never taken for one.
released() {
  if state=$(gh release view "$tag" --json isDraft --jq .isDraft 2>&1); then
    case "$state" in
      true) echo draft ;;
      false) echo published ;;
      *) echo unknown ;;
    esac
  else
    case "$state" in
      *"release not found"*) echo none ;;
      *) echo unknown ;;
    esac
  fi
}
unknown="GitHub could not be asked about a release for $tag; nothing was changed."

need_gh() {
  command -v gh > /dev/null && gh auth status > /dev/null 2>&1 ||
    stop "gh is not installed or not signed in."
}

# The release's text: the notes as they read now, then the checksum in $1.
text_with() {
  text="$tmp/notes.md"
  cat "$notes_file" > "$text"
  printf '\nSHA-256 of the disk image: `%s`\n' "$1" >> "$text"
  echo "$text"
}

if [ "$notes" = yes ]; then
  need_gh
  case "$(released)" in
    none) stop "There is no draft release for $tag to give notes to." ;;
    published) stop "The release $tag is published; this changes only a draft." ;;
    unknown) stop "$unknown" ;;
  esac
  if grep -q "TO FILL" "$notes_file"; then
    stop "The release notes still have parts marked TO FILL."
  fi
  got="$tmp"
  gh release download "$tag" --pattern SHA256SUMS.txt --dir "$got" > /dev/null 2>&1 ||
    stop "SHA256SUMS.txt could not be fetched from the draft for $tag."
  sum=$(awk '/\.dmg$/ { print $1; exit }' "$got/SHA256SUMS.txt")
  name=$(awk '/\.dmg$/ { print $2; exit }' "$got/SHA256SUMS.txt")
  [ -n "$sum" ] || stop "The draft's SHA256SUMS.txt names no disk image."
  # The checksum in the notes must be that of the file people will download.
  attached=$(gh release view "$tag" --json assets \
    --jq ".assets[] | select(.name == \"$name\") | .digest") ||
    stop "$unknown"
  [ "$attached" = "sha256:$sum" ] ||
    stop "The disk image on the draft is missing or is not the one SHA256SUMS.txt lists."
  gh release edit "$tag" --notes-file "$(text_with "$sum")"
  echo "The draft for $tag now has the notes from .github/release-notes.md."
  exit 0
fi

# Stops unless a draft may be made now: nothing published under this tag,
# and an earlier draft only where --replace was given.
may_draft() {
  case "$(released)" in
    published) stop "The release $tag is already published." ;;
    unknown) stop "$unknown" ;;
    draft)
      [ "$replace" = yes ] ||
        stop "There is already a draft for $tag; add --replace to make it again."
      ;;
  esac
}

if [ "$draft" = yes ]; then
  need_gh
  git tag --points-at HEAD | grep -qx "$tag" ||
    stop "This commit is not tagged $tag; a draft is made only from the tagged commit."
  # The tag on GitHub must name this commit too, or the file would be put
  # under a tag that names other source. An annotated tag lists its commit
  # on a second line ending in ^{}, which then comes last.
  there=$(git ls-remote origin "refs/tags/$tag" "refs/tags/$tag^{}" | awk 'END { print $1 }') ||
    stop "The tags on GitHub could not be read."
  [ "$there" = "$(git rev-parse HEAD)" ] ||
    stop "The tag $tag on GitHub is missing or names another commit; push it first."
  may_draft
elif ! git tag --points-at HEAD | grep -qx "$tag"; then
  echo "Rehearsal: this commit is not tagged $tag."
fi

if [ "$built" = yes ]; then
  # The file an earlier run tested, built and gathered, if it is of this
  # very commit and still whole.
  [ "$(cat "$out/COMMIT" 2> /dev/null)" = "$(git rev-parse HEAD)" ] &&
    (cd "$out" && shasum -a 256 -c SHA256SUMS.txt > /dev/null 2>&1) ||
    stop "There is no whole build of this commit in target/release-out/$tag; run without --built."
else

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
report="$tmp/tools.txt"
"$app"/Contents/MacOS/* --tools-report "$report" || true
node scripts/check-tools-report.mjs "$report"

if [ -n "$(git status --porcelain)" ]; then
  stop "Testing or building changed files in the repository, so this build is not of the commit."
fi

rm -rf "$out"
mkdir -p "$out"
cp "$dmg" "$out/"
name=$(basename "$dmg")
(cd "$out" && shasum -a 256 "$name" > SHA256SUMS.txt)
git rev-parse HEAD > "$out/COMMIT"

fi

name=$(awk '{ print $2; exit }' "$out/SHA256SUMS.txt")
sum=$(awk '{ print $1; exit }' "$out/SHA256SUMS.txt")
echo "$out/$name"
echo "$out/SHA256SUMS.txt"
cat "$out/SHA256SUMS.txt"

if [ "$draft" = no ]; then exit 0; fi

# Asked again, since the build took a while: an earlier draft goes only
# where --replace was given.
may_draft
if [ "$(released)" = draft ]; then
  gh release delete "$tag" --yes
fi
gh release create "$tag" --draft --verify-tag --title "$tag" \
  --notes-file "$(text_with "$sum")" "$out/$name" "$out/SHA256SUMS.txt"
