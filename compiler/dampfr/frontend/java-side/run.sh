#!/bin/sh
# Compile and run the Java-side AstDump: dampf's own frontend produces the same dump text
# dampfr-frontend emits, so `diff -u <java> <dampfr>` catches any divergence.
# Depends on the compiler module already being built (processResources + compileJava).
# Usage: ./run.sh <file.c>

set -eu

# Resolve argument paths relative to the invoker's cwd before we chdir.
arg=$(readlink -f -- "$1")

cd "$(dirname "$0")"
HERE=$(pwd)

REPO=$(cd ../../../.. && pwd)
CLASSES="$REPO/compiler/dampf/build/classes/java/main"
RESOURCES="$REPO/compiler/dampf/build/resources/main"
ANTLR=$(find "$HOME/.gradle/caches" -name 'antlr4-runtime-*.jar' | head -1)

if [ ! -d "$CLASSES" ] || [ ! -d "$RESOURCES" ]; then
  echo "compile the compiler module first: ./gradlew :dampf:compileJava :dampf:processResources" >&2
  exit 2
fi
if [ -z "$ANTLR" ]; then
  echo "could not locate antlr4-runtime jar in ~/.gradle/caches" >&2
  exit 2
fi

CP="$CLASSES:$RESOURCES:$ANTLR"

# Compile once (javac caches by mtime).
if [ ! -f "$HERE/AstDump.class" ] || [ "$HERE/AstDump.java" -nt "$HERE/AstDump.class" ]; then
  javac -cp "$CP" -d "$HERE" "$HERE/AstDump.java"
fi

exec java -cp "$HERE:$CP" AstDump "$arg" "$REPO/lib/include"
