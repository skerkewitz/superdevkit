# rust-spike

A spike to measure the real cost of porting dampf's frontend from Java to Rust.

Not a product. Not on the roadmap. Throwaway when the measurement is in.

## What it does

Takes a `.c` file, preprocesses, lexes, parses and type-checks it, and prints a textual
AST dump. The dump is compared against Java dampf's dump of the same file; a matching dump
means the Rust frontend produces the same typed AST as Java dampf.

No backend. No codegen. No ROM. The spike answers one question only: how fast can the
frontend be ported, and what hurts.

## Scope

Grows one test at a time. Starts with `wrap8.c` (plain arithmetic). The current
coverage is in `JOURNAL.md`.

## Running

    cargo run -- ast-dump <path-to-c-file>

## Why Rust

See the chat summary. Short version: smaller release (no JRE), faster startup,
embeddable (WASM, static lib). All of which the spike does not demonstrate — it only
measures how much the port costs.
