//! The programs of `fixtures/interrupts/` with an interrupt before every instruction of their main code
//! (`runner::interrupts`): no handler may touch what the main code holds, and the globals must still be the PC's.
//! The fixture's handlers compute the same values each time they come, so the results do not depend on how often
//! that is. From dampfrLirRunDiff, which ran them with dampfr's functions in dampf's ROM.

mod runner;

use std::path::{Path, PathBuf};

use runner::interrupts::{self, Mode};
use runner::{observed, pc, snes};

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/interrupts");
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "c")).collect();
    out.sort();
    out
}

fn work(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("interrupt_anywhere").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn an_interrupt_before_every_instruction_changes_nothing() {
    let fixtures = fixtures();
    assert!(!fixtures.is_empty());
    for source in &fixtures {
        let name = source.file_stem().unwrap().to_string_lossy().to_string();
        let work = work(&name);
        let globals = observed::of(&runner::front_end(source).unwrap());
        let built = snes::build(source, &work).unwrap();
        let on_pc = pc::wrap(&pc::run(source, "test_main", &globals, &work).unwrap(), &globals);
        for mode in [Mode::AnywhereIrq, Mode::AnywhereNmi] {
            let checked = interrupts::run(&built, mode).unwrap();
            assert_eq!(checked.wrong, None, "{name}, {mode:?}");
            assert_eq!(snes::values(&built, &globals, &checked.wram), on_pc, "{name}, {mode:?}");
        }
    }
}

/// Without the places of the contexts' pages, every page is the main code's: what a handler writes to its own is
/// reported.
#[test]
fn a_handler_that_writes_outside_its_pages_is_reported() {
    let source = &fixtures()[0];
    let built = snes::build(source, &work("outside")).unwrap();
    assert!(built.labels.contains_key("dampf_nmi_dp") && built.labels.contains_key("dampf_irq_dp"));
    let mut labels = built.labels.clone();
    labels.remove("dampf_nmi_dp");
    labels.remove("dampf_irq_dp");
    let wrong = interrupts::run(&snes::Built { rom: built.rom.clone(), labels }, Mode::AnywhereIrq).unwrap().wrong.unwrap();
    assert!(wrong.starts_with("an ") && wrong.ends_with("which is not its own (NMI $1E00, IRQ $1E00)"), "{wrong}");
}
