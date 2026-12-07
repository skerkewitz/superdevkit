#!/bin/sh
# Compile and run the Java-side AstDump for the rust-spike measurement.
# Depends on the compiler module already being built (./gradlew :compiler:compileJava).
# Usage: ./run.sh <file.c>

set -eu
cd "$(dirname "$0")"

REPO=$(cd ../.. && pwd)
CLASSES="$REPO/compiler/build/classes/java/main"
ANTLR=$(find "$HOME/.gradle/caches" -name 'antlr4-runtime-*.jar' | head -1)
RESOURCES="$REPO/compiler/build/resources/main"

if [ ! -d "$CLASSES" ]; then
  echo "compile the compiler module first: ./gradlew :compiler:compileJava" >&2
  exit 2
fi
if [ -z "$ANTLR" ]; then
  echo "could not locate antlr4-runtime jar in ~/.gradle/caches" >&2
  exit 2
fi

CP="$CLASSES:$RESOURCES:$ANTLR"

# Compile once (cheap; javac caches).
javac -cp "$CP" -d . AstDump.java

java -cp ".:$CP" AstDump "$@"
