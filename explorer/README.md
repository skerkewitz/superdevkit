# dampf explorer

A local two-pane web view of dampf's compilation: C on the left, the 65816 assembly dampf writes
on the right. Modelled after [Compiler Explorer](https://godbolt.org): change the code, see the
assembly change. Useful while learning the subset, judging what the optimizer did, or showing
others what the compiler emits.

## Running

```
./gradlew :explorer:run
```

Then open http://127.0.0.1:17272 in a browser. Options:

```
./gradlew :explorer:run --args="--port 8080"
./gradlew :explorer:run --args="--host 0.0.0.0"    # LAN access
./gradlew :explorer:installDist                     # a launcher in explorer/build/install
```

## Toggles

- **backend**: `MIR` (the optimizing back end, the default dampf uses) or `naive` (straight
  from the AST, used for tests). Switching compares the two outputs side by side.
- **keep inlined code**: by default, a function inlined at every call site has no body in the ROM
  (ADR-6FVMCY48). Turn this on to see the standalone body as well.
- **hide directives**: hide `.p816`, `.a16`, `.segment`, `.import` and similar assembler
  directives, so only instructions and labels are shown.
- **hide comments**: hide `; ...` lines, which otherwise show the source line, cycles, and
  dampf's reasoning.
- **source/asm line map**: hover an asm line, and every asm line that comes from the same C line
  is highlighted. Uses the `.dbg line, "main.c", N` directives dampf emits.

Ctrl+Enter in the editor triggers a compile without waiting for the autocompile.

## How it works

A tiny Java HTTP server (jdk.httpserver) in-process calls `dampf.Compiler.compile(Options)`
with the source written to a temp directory, then returns `{asm, warnings, errors, lineMap}` as
JSON. The static UI (`index.html`, `app.js`, `app.css`) lives on the class path and is served
from `/`.

## Future: integration with the real Compiler Explorer

`godbolt.org` runs compilers as subprocesses under a shim that speaks its
[compiler API](https://github.com/compiler-explorer/compiler-explorer/blob/main/docs/API.md).
A dampf adapter is small: `CompileService.compile(source, backend, ...)` is the only thing that
needs wrapping. The output shape of `Response.toJson()` is already close to CE's — add source/asm
mappings and labels, and the `CompilationInfo` object they expect.

The explorer module is kept separate from `cli/` so a later split (standalone WAR, native image,
or a docker image for the CE pool) does not touch the compiler or the kit's installation.
