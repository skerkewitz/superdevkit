// superdevkit, a development kit for SNES games (ADR-6F3CJX8T): dampf, its compiler, in compiler/dampf/,
// the superdevkit command in cli/ (ADR-6F3CJZBY and ADR-6F60Z9QJ), and the dampf explorer web UI
// in explorer/ (a local two-pane web view of C and the assembly dampf writes for it). dampfr, the
// Rust compiler in compiler/dampfr/, is a Cargo workspace; the root build file runs it.
rootProject.name = "superdevkit"
include("dampf", "cli", "explorer")
project(":dampf").projectDir = file("compiler/dampf")
