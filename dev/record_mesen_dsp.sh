#!/bin/sh
# Records in Mesen what Krautrecker's driver writes into the DSP for a song, the reference of
# RachaelDriverTest: plays the song's .spc headless (dev/mesen_dsp.lua) to 40 ticks past its end,
# so the loop back is in it, and writes every DSP write with the driver's tick, "tick reg value".
# Mesen calls the SPC700's callbacks only for a .spc, so this takes the song's export as
# Krautrecker writes it (Export for SNES, with song.spc), not the stripped zip of the repository.
#   dev/record_mesen_dsp.sh "Sprite Run.snes.zip" compiler/dampf/src/test/resources/rachael/sprite_run-mesen.txt
# MESEN=<path> picks Mesen (default: MesenCE in .mesen/, dev/mesen.sh).
set -e
cd "$(dirname "$0")/.."
: "${2:?usage: dev/record_mesen_dsp.sh EXPORT.zip OUT.txt}"
ZIP=$(realpath "$1")
OUT=$2
. dev/mesen.sh
TICKS=$(python3 -I -c 'import json, sys, zipfile
m = json.loads(zipfile.ZipFile(sys.argv[1]).read("manifest.json"))
print(m["loop"]["totalTicks"] + 40)' "$ZIP")
if command -v flock > /dev/null 2>&1; then
    exec 9> "$MESEN_DIR/example_check.lock"
    flock 9
fi
python3 -I -c 'import sys, zipfile
open(sys.argv[2], "wb").write(zipfile.ZipFile(sys.argv[1]).read("song.spc"))' "$ZIP" "$MESEN_DIR/mesen_dsp.spc"
cp dev/mesen_dsp.lua "$MESEN_DIR/mesen_dsp.lua"
echo "$TICKS" > "$MESEN_DIR/mesen_dsp_ticks.txt"
rm -f "$MESEN_DIR/mesen_dsp.txt"
# Mesen's audio player ends a .spc at a track length or after 3 s it counts as silence
(cd "$MESEN_DIR" && LD_LIBRARY_PATH="$PWD/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" timeout 600 ./"$(basename "$MESEN")" \
    --testrunner --timeout=500 mesen_dsp.spc mesen_dsp.lua \
    --audio.AudioPlayerAutoDetectSilence=false --audio.AudioPlayerEnableTrackLength=false > /dev/null 2>&1) || true
[ -f "$MESEN_DIR/mesen_dsp.txt" ] || { echo "record: Mesen wrote no mesen_dsp.txt"; exit 1; }
[ "$(tr -d "\r" < "$MESEN_DIR/mesen_dsp.txt" | tail -1)" = end ] || { echo "record: Mesen stopped before tick $TICKS"; exit 1; }
{
    echo "# Krautrecker's driver in Mesen: every DSP write from PLAY on, \"tick reg value\", $TICKS ticks"
    echo "# (dev/record_mesen_dsp.sh, from the song's .spc; RachaelDriverTest)"
    tr -d "\r" < "$MESEN_DIR/mesen_dsp.txt" | grep -v "^end$"
} > "$OUT"
rm -f "$MESEN_DIR/mesen_dsp.txt" "$MESEN_DIR/mesen_dsp.spc" "$MESEN_DIR/mesen_dsp.lua" "$MESEN_DIR/mesen_dsp_ticks.txt"
echo "$(grep -vc '^#' "$OUT") DSP writes in $TICKS ticks: $OUT"
