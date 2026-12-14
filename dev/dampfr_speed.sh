#!/bin/bash
# How fast the Rust compiler is, and whether it still writes the same: N programs of each random
# generator and the 12 examples, one after another.
#   dev/rust_speed.sh                  100 of each generator, against Java: times, and the same ROMs
#   dev/rust_speed.sh 20               20 of each
#   OLD=path/to/rust-codegen dev/rust_speed.sh    also against that older build of the Rust compiler: times,
#                                      and the same ROM, assembly, labels, debug file and timing report
#   JAVA=no OLD=... dev/rust_speed.sh  without Java, which takes most of the time
#   JAVA=no OLD=... JOBS=12 dev/rust_speed.sh     only the comparison of the files, 12 programs at once (no times)
# Java compiles the random programs in one process, so it is warm after the first few; Rust starts a
# process for each. For the examples both start a process each. Look at `uptime` first: the times mean
# something on a quiet machine only, "cpu" (user + system) still the most on a busy one.
# The files are in build/rustSpeed/. For a comparison before a change: copy
# rust-codegen/target/release/rust-codegen somewhere, change, then give the copy as OLD.
set -e
cd "$(dirname "$0")/.."
N=${1:-100}
JOBS=${JOBS:-1}
OUT=$(pwd)/build/rustSpeed
NEW=$(pwd)/rust-codegen/target/release/rust-codegen
export OUT
(cd rust-codegen && cargo build --release --quiet)
if [ ! -e build/rustExamplesDiff/examples/hello/hello.args ] || [ ! -x build/install/superdevkit/bin/dampf ]; then
    ./gradlew -q rustExamplesDiff installDist # writes the argument files of the examples
fi
./gradlew -q :compiler:soakClasspath
CP=$(cat compiler/build/soak/classpath.txt)
rm -rf "$OUT"
mkdir -p "$OUT"/{programs,classes,java}
javac -cp "$CP" -d "$OUT/classes" rust-codegen/java-side/SpeedBench.java
BENCH="java -Xmx2g -XX:+UseSerialGC -Ddampf.include=compiler/src/main/resources/dampf/include -cp $OUT/classes:$CP dampf.exec.SpeedBench"
$BENCH gen "$OUT/programs" "$N"

build() { # compiler, folder of its files, names...: an example's or a random program's build
    local compiler=$1 folder=$2
    shift 2
    for p; do
        mkdir -p "$folder/$p"
        if [ -e "$OUT/programs/$p.c" ]; then
            "$compiler" build --entry test_main -o "$folder/$p/$p.sfc" "$OUT/programs/$p.c"
        else
            "$compiler" build "@build/rustExamplesDiff/examples/$p/$p.args" -o "$folder/$p/$p.sfc"
        fi > "$folder/$p/log" 2>&1 || echo "$p FAILED, see $folder/$p/log"
    done
}
export -f build
timed() { # label, compiler, folder, names...
    local label=$1 TIMEFORMAT='%R %U %S' times
    shift
    if [ "$JOBS" -gt 1 ]; then
        printf '%s\n' "${@:3}" | xargs -P "$JOBS" -I{} bash -c 'build "$@"' _ "$1" "$2" {}
        return
    fi
    { times=$({ time build "$@" >&3 2>&4; } 2>&1); } 3>&1 4>&2
    echo "$times" | awk -v l="$label" '{ printf "  %-15s %7.2f s  (cpu %7.2f s)\n", l, $1, $2 + $3 }'
}
same() { # folder, the other folder, endings: whether the files are the same (but for the time in a debug file)
    local a=$1 b=$2 n=0 differ=0 f other
    shift 2
    for ending; do
        for f in "$a"/*/*"$ending"; do
            n=$((n + 1))
            other=$b/$(basename "$(dirname "$f")")/$(basename "$f")
            [ -e "$other" ] || other=$b/$(basename "$f")
            cmp -s <(sed 's/,mtime=0x[0-9A-F]*//' "$f") <(sed 's/,mtime=0x[0-9A-F]*//' "$other") || { differ=$((differ + 1)); echo "  DIFFERENT: $f $other"; }
        done
    done
    echo "  $((n - differ)) of $n files the same ($*) as in $b"
    [ "$differ" = 0 ] || FAILED=yes
}

uptime
echo "== $N programs of each generator"
for g in random loop counting copy; do
    # shellcheck disable=SC2046
    timed "rust $g" "$NEW" "$OUT/new" $(seq -f "$g%.0f" "$N")
    # shellcheck disable=SC2046
    [ -z "$OLD" ] || timed "old  $g" "$OLD" "$OUT/old" $(seq -f "$g%.0f" "$N")
done
[ "$JAVA" = no ] || $BENCH compile "$OUT/programs" "$N" "$OUT/java"
echo "== the examples"
for args in build/rustExamplesDiff/examples/*/*.args; do
    e=$(basename "$args" .args)
    timed "rust $e" "$NEW" "$OUT/new" "$e"
    [ -z "$OLD" ] || timed "old  $e" "$OLD" "$OUT/old" "$e"
    [ "$JAVA" = no ] || timed "java $e" build/install/superdevkit/bin/dampf "$OUT/java" "$e"
done
echo "== the files"
[ -z "$OLD" ] || same "$OUT/old" "$OUT/new" .sfc .s .lbl .dbg .timing.txt
[ "$JAVA" = no ] || same "$OUT/new" "$OUT/java" .sfc
grep -l . "$OUT"/*/*/log 2> /dev/null | xargs -r grep -L "^wrote" | sed 's/^/  no ROM: /'
uptime
[ -z "$FAILED" ]
