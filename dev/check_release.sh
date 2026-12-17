#!/usr/bin/env bash
# Checks a Linux release zip the way a user gets it: unpacks it into a folder with a space in its
# name and builds an example for the SNES and the desktop with what the zip holds; for the SNES also
# with compiler = "dampfr", which must write what dampf writes (ADR-6HB5FPXW). It starts the studio on
# the example, which must serve its page and find the zip's command (ADR-6HEFQG2N). JAVA_HOME points
# nowhere, so a launcher that does not take the zip's own Java fails. Windows: check_release.ps1.
#
#   dev/check_release.sh build/release/superdevkit-<version>-linux-x64.zip
set -euo pipefail

zip=$(realpath "${1:?usage: dev/check_release.sh <zip>}")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
dir="$tmp/a folder"
mkdir "$dir"
unzip -q "$zip" -d "$dir"
home=$(find "$dir" -mindepth 1 -maxdepth 1 -type d)
export JAVA_HOME=/nonexistent
unset EMCC

version=$(cat "$home/VERSION")
[[ $("$home/bin/superdevkit" --version) == "superdevkit $version" ]] || { echo "superdevkit: wrong version" >&2; exit 1; }
[[ $("$home/bin/dampf" --version) == *"$version"* ]] || { echo "dampf: wrong version" >&2; exit 1; }
[[ $("$home/bin/dampfr" --version) == "dampfr $version" ]] || { echo "dampfr: wrong version" >&2; exit 1; }
[[ -f "$home/raylib/web/include/raylib.h" ]] || { echo "no raylib for the web" >&2; exit 1; }

cd "$dir"
"$home/bin/superdevkit" init hello
cd hello
"$home/bin/superdevkit" build snes
[[ -s build/snes/hello.sfc ]] || { echo "no ROM" >&2; exit 1; }
# dampfr: the same ROM and files beside it; the labels in any order, the debug file without the times
mv build/snes build/snes-dampf
sed -i '1i compiler = "dampfr"' superdevkit.toml
"$home/bin/superdevkit" build snes
for f in build/snes-dampf/*; do
    n=$(basename "$f")
    case $n in
        *.lbl) cmp <(sort "$f") <(sort "build/snes/$n") ;;
        *.dbg) cmp <(sed 's/,mtime=0x[0-9A-F]*//' "$f") <(sed 's/,mtime=0x[0-9A-F]*//' "build/snes/$n") ;;
        *) cmp "$f" "build/snes/$n" ;;
    esac || { echo "dampfr wrote another $n than dampf" >&2; exit 1; }
done
sed -i '1d' superdevkit.toml
# the studio: its page from the zip, and the zip's command for building the game
"$home/bin/superdevkit" studio . --no-open > "$tmp/studio.log" 2>&1 &
for _ in $(seq 60); do grep -q 'http://127.0.0.1' "$tmp/studio.log" && break; sleep 0.5; done
url=$(grep -o 'http://127.0.0.1:[0-9]*/?token=[0-9a-f]*' "$tmp/studio.log") || { cat "$tmp/studio.log"; echo "the studio did not start" >&2; exit 1; }
page=$(curl -sf "$url" || true)
project=$(curl -sf -H "Authorization: Bearer ${url##*token=}" "${url%%/\?*}/api/project" || true)
pkill -f -- "$home/bin/superdevkit-studio" || true
wait || true
[[ $page == *"<title>superdevkit studio</title>"* ]] || { echo "the studio served no page" >&2; exit 1; }
[[ $project == *'"superdevkit":true'* ]] || { echo "the studio found no superdevkit command: $project" >&2; exit 1; }
log=$("$home/bin/superdevkit" build linux)
echo "$log"
[[ -x build/linux/hello ]] || { echo "no desktop program" >&2; exit 1; }
[[ $log != *fetching* ]] || { echo "raylib was fetched, the zip should hold it" >&2; exit 1; }
echo "release zip checked: superdevkit $version"
