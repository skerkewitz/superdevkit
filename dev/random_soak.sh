#!/bin/sh
# A long run of random programs before a release (docs/testing.md, Random programs): N programs of
# each generator (default 5,000), starting at a seed (default: today's, as the build takes it for
# the loop programs; the others start at 1). A failure names its seed and the command that runs
# that program alone.
#   dev/random_soak.sh                 5,000 of each, today's seeds
#   dev/random_soak.sh 20000           20,000 of each
#   dev/random_soak.sh 5000 1234000    starting at seed 1234000
#   JOBS=4 dev/random_soak.sh          4 programs at once (default: as many as the machine has cores)
# The programs are dampfr's tests of random programs (compiler/dampfr/codegen/tests/random.rs) with
# DAMPFR_RANDOM=N and DAMPFR_RANDOM_SEED=S, built in release: one test process per generator, its
# programs on JOBS threads, the PC's side in batches of 25. A program that passes leaves no files;
# a failing one keeps its folder in compiler/dampfr/target/tmp/random/. The logs are in build/soak/.
set -e
cd "$(dirname "$0")/.."
COUNT=${1:-5000}
OUT=$(pwd)/build/soak
rm -rf "$OUT"
mkdir -p "$OUT"
cd compiler/dampfr
cargo test --release --quiet -p dampfr-codegen --test random --no-run
for gen in loop counting copy random; do
    echo "$gen: $COUNT programs"
    env DAMPFR_RANDOM="$COUNT" ${2:+DAMPFR_RANDOM_SEED=$2} ${JOBS:+DAMPFR_RANDOM_JOBS=$JOBS} \
        cargo test --release --quiet -p dampfr-codegen --test random "${gen}_programs_match_the_pc" -- --exact --nocapture \
        > "$OUT/$gen.log" 2>&1 || true
    grep -h " programs, [0-9]* fail$" "$OUT/$gen.log" || true
done
FAILURES=$(grep -h " FAILED: " "$OUT"/*.log | cut -c1-300 || true)
KNOWN=$(grep -h " KNOWN: " "$OUT"/*.log | cut -c1-300 || true)
if [ -n "$KNOWN" ]; then
    echo "$KNOWN"
    echo "known, not counted as failures (docs/testing.md, Random programs): $(echo "$KNOWN" | wc -l)"
fi
if [ -n "$FAILURES" ]; then
    echo "$FAILURES"
    echo "random programs FAILED (the messages in $OUT/*.log)"
    exit 1
fi
if [ "$(grep -l "test result: ok. 1 passed" "$OUT"/*.log | wc -l)" -ne 4 ]; then
    echo "a generator did not finish (see $OUT/*.log)"
    exit 1
fi
echo "random programs: all $(( COUNT * 4 )) passed"
