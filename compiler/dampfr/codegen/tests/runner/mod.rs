//! The runner of the tests that run programs (docs/test-migration.md, "What has to come first"): a program's
//! globals ([`observed`]) and their values on the PC, built by clang ([`pc`]), and on the SNES, built by dampfr and
//! run in dampfr-emu ([`snes`]), where every call is measured against its static bounds ([`timing`]). Ported from
//! `dampf.exec`.

#![allow(dead_code)] // each test file uses part of it

pub mod hoisted_load;
pub mod interrupts;
pub mod mir;
pub mod observed;
pub mod pc;
pub mod random;
pub mod snes;
pub mod timing;

use std::path::{Path, PathBuf};

use dampfr_frontend::ast::Program;
use dampfr_frontend::front_end::{self, Source};
use dampfr_frontend::pp;

/// The repository's top folder.
pub fn top() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The kit's public headers (lib/include): a test program may include sdevkit/easy/publish.h.
pub fn kit_include() -> PathBuf {
    top().join("lib/include")
}

/// dampf's own headers (`dampf.h`, `stdint.h`, `string.h`), which dampfr builds into itself from this folder.
pub fn dampf_headers() -> PathBuf {
    top().join("compiler/dampf/src/main/resources/dampf/include")
}

/// The program of one file as dampfr's front end reads it, with the kit's headers on the include path; the
/// errors as dampfr prints them.
pub fn front_end(source: &Path) -> Result<Program, String> {
    let source = Source {
        path: source.display().to_string(),
        options: pp::Options { include_dirs: vec![kit_include().display().to_string()], ..pp::Options::default() },
    };
    front_end::program(&[source]).map(|checked| checked.program)
        .map_err(|errors| errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))
}

/// Whether the values of `what` are the PC's; the first that are not, if any.
pub fn same(on_pc: &pc::Values, got: &pc::Values, what: &str) -> Result<(), String> {
    let differ: Vec<String> = on_pc.iter().zip(got).filter(|(a, b)| a != b)
        .map(|((path, pc), (_, other))| format!("{path}: PC {pc}, {what} {other}")).collect();
    if differ.is_empty() {
        return Ok(());
    }
    Err(format!("{} of {} values differ on the {what}: {}", differ.len(), on_pc.len(), differ.iter().take(8).cloned().collect::<Vec<_>>().join("; ")))
}
