#!/usr/bin/env bash
# Which of this check's findings on mek's app Rune's Runtime::a11y_audit has too, and which of the audit's it misses.
#
#   scripts/scoreboard.sh MEK_SHA RUNE_SHA
#
# Both are full commits: tinkworks/mek, whose app/ is read and drawn, and anomalyco/rune, which draws it. Works in
# target/scoreboard (or $SCOREBOARD_DIR) and keeps the build there: the first run compiles Rune.
# Exit 0: the audit has every finding of a rule that both have. 1: it lacks some. 2: no answer.
set -euo pipefail
trap 'echo "scoreboard: no answer (line $LINENO)" >&2; exit 2' ERR
cd "$(dirname "$0")/.."

mek=${1:-} rune=${2:-}
for sha in "$mek" "$rune"; do
  [[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "usage: scripts/scoreboard.sh MEK_SHA RUNE_SHA (full commits)" >&2; exit 2; }
done

here=$PWD
work=${SCOREBOARD_DIR:-target/scoreboard}
mkdir -p "$work"
work=$(cd "$work" && pwd)

# mek at its commit, without anything an earlier run left.
if [[ ! -d "$work/mek/.git" ]]; then
  git init -q "$work/mek"
  git -C "$work/mek" remote add origin https://github.com/tinkworks/mek
fi
git -C "$work/mek" cat-file -e "$mek^{commit}" 2>/dev/null || git -C "$work/mek" fetch -q --depth 1 origin "$mek"
git -C "$work/mek" checkout -q --force --detach "$mek"
git -C "$work/mek" clean -qfdx

# The copy that is drawn: beside app/, so that its paths to mek's crates hold.
app=$work/mek/app
copy=$work/mek/app-marked
cp -R "$app" "$copy"
scoreboard() { cargo run -q --release --manifest-path "$here/Cargo.toml" --example scoreboard -- "$@"; }
scoreboard mark "$app/src" "$copy/src"
cat "$here/scripts/scoreboard/site.rs" >>"$copy/src/lib.rs"
printf '\n#[path = "%s"]\nmod a11y_scoreboard;\n' "$here/scripts/scoreboard/audit.rs" >>"$copy/src/tests.rs"

# The audit is of the Rune asked for, whichever the app pins.
sed -E "s#(git = \"https://github.com/anomalyco/rune\", rev = \")[0-9a-f]+#\\1$rune#" "$app/Cargo.toml" >"$copy/Cargo.toml"
grep -q "anomalyco/rune\", rev = \"$rune\"" "$copy/Cargo.toml"

rm -rf "$work/audit"
mkdir "$work/audit"
(cd "$copy" && CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_TARGET_DIR="$work/build" SCOREBOARD_OUT="$work/audit" \
  cargo test --lib -- a11y_scoreboard >"$work/draw.log" 2>&1) || { tail -40 "$work/draw.log" >&2; false; }
cat "$work"/audit/*.tsv >"$work/audit.tsv"

echo "mek $mek, Rune $rune"
code=0
cd "$app"
scoreboard score src "$work/audit.tsv" || code=$?
exit "$code"
