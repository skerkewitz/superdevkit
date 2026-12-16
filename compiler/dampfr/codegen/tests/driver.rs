//! What `dampfr build` does with the definitions of `-D` and with DAMPF_BUDGET in the wrong place. The cases are
//! those of `dampf.LibraryDefinesTest` and the one of `dampf.BudgetTest` that was not yet in a Rust test.

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A folder of its own for each call, emptied first: the tests run at once.
fn folder() -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("driver").join(CALLS.fetch_add(1, Ordering::Relaxed).to_string());
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn dampfr(args: &[&str]) -> Output { Command::new(env!("CARGO_BIN_EXE_dampfr")).args(args).output().expect("dampfr runs") }

#[test]
fn the_defines_reach_the_programs_files_and_not_the_librarys() {
    let dir = folder();
    let game = dir.join("game.c");
    std::fs::write(&game, "#if !defined(LEVELS) || LEVELS != 3 || SDEVKIT_SRAM_SIZE != 8
#error the program's file did not get its defines
#endif
void lib_init(void);
void main(void) { lib_init(); }
").unwrap();
    let lib = dir.join("lib.c");
    std::fs::write(&lib, "#if defined(LEVELS) || SDEVKIT_SRAM_SIZE != 8
#error the library got the program's defines, or not the save RAM's
#endif
void lib_init(void) { }
").unwrap();
    let rom = dir.join("game.sfc");
    let (game, lib, rom) = (game.to_str().unwrap(), lib.to_str().unwrap(), rom.to_str().unwrap());
    let run = dampfr(&["build", "-o", rom, "-DLEVELS=3", "--sram", "8", game, "--lib", lib]);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    // the library's file as one of the program's gets the definitions
    let run = dampfr(&["build", "-o", rom, "-DLEVELS=3", "--sram", "8", game, lib]);
    let message = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{message}");
    assert!(message.contains("the library got the program's defines"), "{message}");
}

#[test]
fn a_budget_belongs_in_front_of_a_definition() {
    let dir = folder();
    let source = dir.join("t.c");
    std::fs::write(&source, "#include <stdint.h>
#include <dampf.h>
uint8_t t[32];
uint16_t s;
void sum(void) {
    uint8_t i;
    for (i = 0; i < 32; i++) {
        s = (uint16_t)(s + t[i]);
    }
}
DAMPF_BUDGET(100) void sum(void);
void test_main(void) { sum(); }
").unwrap();
    let rom = dir.join("t.sfc");
    let run = dampfr(&["build", "--entry", "test_main", "-o", rom.to_str().unwrap(), source.to_str().unwrap()]);
    let message = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{message}");
    assert!(message.contains("DAMPF_BUDGET belongs in front of a function definition"), "{message}");
}
