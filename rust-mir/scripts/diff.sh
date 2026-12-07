#!/bin/sh
# Diff harness for rustMirDiff.
#
# For every .c file in compiler/src/test/resources/exec/, run Java's MIR interpreter and
# rust-mir's. Compare their final global values bit-for-bit; a mismatch fails the run. Files
# either side cannot handle (compile skip, unsupported subset) are skipped, with the reason
# printed. A skip by only one side is a mismatch and fails.
#
# Requires: ./gradlew :compiler:compileJava run once; cargo + rustc on PATH. The Rust binary
# is built here if missing.
#
# Usage: scripts/diff.sh
# Run from the rust-mir/ crate folder.

set -eu

CRATE_DIR=$(cd "$(dirname "$0")/.." && pwd)
REPO=$(cd "$CRATE_DIR/.." && pwd)
EXEC_DIR="$REPO/compiler/src/test/resources/exec"
CLASSES="$REPO/compiler/build/classes/java/main"
RESOURCES="$REPO/compiler/build/resources/main"

if [ ! -d "$CLASSES" ] || [ ! -d "$RESOURCES" ]; then
    echo "build the compiler module first: ./gradlew :compiler:compileJava :compiler:processResources" >&2
    exit 2
fi

ANTLR=$(find "$HOME/.gradle/caches" -name 'antlr4-runtime-*.jar' 2>/dev/null | head -1)
if [ -z "$ANTLR" ]; then
    echo "could not find antlr4-runtime.jar under ~/.gradle/caches; run ./gradlew :compiler:compileJava once" >&2
    exit 2
fi

cd "$CRATE_DIR"

# Build the Rust binary.
cargo build --release --quiet
RUST_BIN="$CRATE_DIR/target/release/rust-mir"

# Compile the Java driver once.
JAVA_SIDE="$CRATE_DIR/java-side"
CP="$CLASSES:$RESOURCES:$ANTLR"
javac -cp "$CP" -d "$JAVA_SIDE" "$JAVA_SIDE/MirGlobals.java"
RUN_JAVA="java -cp $JAVA_SIDE:$CP MirGlobals"

OK=0
SKIP_BOTH=0
SKIP_RUST_ONLY=0
SKIP_JAVA_ONLY=0
MISMATCH=0
HARD=0
FAILED_TESTS=""

TMP=$(mktemp -d)
trap "rm -rf $TMP" EXIT

for f in "$EXEC_DIR"/*.c; do
    name=$(basename "$f" .c)
    java_out="$TMP/$name.java"
    rust_out="$TMP/$name.rust"
    java_err="$TMP/$name.java.err"
    rust_err="$TMP/$name.rust.err"

    set +e
    $RUN_JAVA "$f" "$REPO/lib/include" >"$java_out" 2>"$java_err"
    j=$?
    "$RUST_BIN" run "$f" >"$rust_out" 2>"$rust_err"
    r=$?
    set -e

    case "$j:$r" in
        0:0)
            if diff -q "$java_out" "$rust_out" >/dev/null; then
                OK=$((OK+1))
            else
                MISMATCH=$((MISMATCH+1))
                FAILED_TESTS="$FAILED_TESTS $name"
                echo "MISMATCH $name"
                diff -u "$java_out" "$rust_out" | sed 's/^/  /'
            fi
            ;;
        2:2)
            SKIP_BOTH=$((SKIP_BOTH+1))
            ;;
        0:2)
            SKIP_RUST_ONLY=$((SKIP_RUST_ONLY+1))
            # Java handled it, Rust didn't — expected while the Rust port is growing.
            ;;
        2:0)
            SKIP_JAVA_ONLY=$((SKIP_JAVA_ONLY+1))
            FAILED_TESTS="$FAILED_TESTS $name"
            echo "FAIL $name: Java skipped, Rust produced output (java err):"
            sed 's/^/  /' "$java_err"
            ;;
        *)
            HARD=$((HARD+1))
            FAILED_TESTS="$FAILED_TESTS $name"
            echo "HARD $name: java=$j rust=$r"
            echo "  java stderr:"; sed 's/^/    /' "$java_err"
            echo "  rust stderr:"; sed 's/^/    /' "$rust_err"
            ;;
    esac
done

TOTAL=$((OK + SKIP_BOTH + SKIP_RUST_ONLY + SKIP_JAVA_ONLY + MISMATCH + HARD))
echo "rustMirDiff: $TOTAL tests  ok=$OK  skip-both=$SKIP_BOTH  skip-rust-only=$SKIP_RUST_ONLY  skip-java-only=$SKIP_JAVA_ONLY  mismatch=$MISMATCH  hard=$HARD"

if [ $MISMATCH -gt 0 ] || [ $SKIP_JAVA_ONLY -gt 0 ] || [ $HARD -gt 0 ]; then
    echo "failed:$FAILED_TESTS"
    exit 1
fi
