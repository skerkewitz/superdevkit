//! The ways through a handler that C rarely gives; the programs in `fixtures/` compare the rest with
//! dampf's numbers.

use super::*;
use crate::lir::{self, LUnit};

const WAIT: &str = "\
.proc wait
w1:
        lda     f:$004212
        and     #$0040
        beq     w1
        nop
        rtl
.endproc
";

fn unit(text: &str) -> LUnit {
    lir::parser::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// The window of a handler with this code, beside the function `wait` and `more`. A function without
/// code here takes 1,000 master cycles, `forever` has no worst case.
fn window(body: &str, more: &str) -> Window {
    let unit = unit(&format!("{WAIT}{more}.proc handler\n{body}        rtl\n.endproc\n"));
    let functions: HashMap<&str, &LFunction> = unit.items.iter()
        .filter_map(|i| if let LItem::Function(f) = i { Some((f.name(), &**f)) } else { None }).collect();
    let code_of = |label: &str| functions.get(label).copied();
    let bound_of = |label: &str| if label == "forever" { Bound::new(0, UNBOUNDED) } else { Bound::new(0, 1000) };
    let speeds = Speeds::fast();
    IrqWindow::new(&speeds, "wait", &code_of, &bound_of).of(functions["handler"])
}

fn worst(body: &str) -> Option<i64> {
    let w = window(body, "");
    assert!(w.waits);
    w.worst
}

const POLL: &str = "p:\n        lda     f:$004212\n        and     #$0040\n        beq     p\n";
const WRITE: &str = "        sta     f:$002100\n"; // 4 bytes from FastROM at 6 and two registers at 6
const WRITE_CYCLES: i64 = 36;
const NOP: i64 = 12;
const RTL: i64 = 42;
const JSL: i64 = 54;

#[test]
fn a_handler_that_does_not_wait_has_no_window() {
    assert_eq!(window(WRITE, ""), Window { waits: false, worst: None });
    // (a read of the flag that is in no loop)
    assert_eq!(window(&format!("        lda     f:$004212\n{WRITE}"), ""), Window { waits: false, worst: None });
}

#[test]
fn the_count_goes_from_the_wait_to_the_last_write() {
    assert_eq!(worst(POLL), None);
    assert_eq!(worst(&format!("{WRITE}{POLL}{WRITE}        nop\n")), Some(WRITE_CYCLES));
    assert_eq!(worst(&format!("{POLL}        nop\n{WRITE}{WRITE}")), Some(NOP + 2 * WRITE_CYCLES));
    // not the PPU's: the sound registers, RAM, another bank
    assert_eq!(worst(&format!("{POLL}        sta     f:$002140\n        sta     f:$7E2100\n        sta     f:_x\n")), None);
    assert_eq!(worst(&format!("{POLL}        sta     f:$80213F\n")), Some(WRITE_CYCLES));
}

#[test]
fn a_loop_may_be_left_by_a_branch_forward() {
    let body = format!("p:\n        lda     f:$004212\n        and     #$0040\n        bne     out\n        bra     p\nout:\n{WRITE}");
    assert_eq!(worst(&body), Some(WRITE_CYCLES));
}

#[test]
fn a_call_of_the_wait_counts_its_return() {
    assert_eq!(worst(&format!("        jsl     wait\n{WRITE}")), Some(NOP + RTL + WRITE_CYCLES));
}

#[test]
fn a_second_wait_starts_the_count_anew() {
    let body = format!("{POLL}{WRITE}        jsl     wait\n        nop\n        nop\n        nop\n{WRITE}");
    assert_eq!(worst(&body), Some(NOP + RTL + 3 * NOP + WRITE_CYCLES));
}

#[test]
fn a_callee_writes_in_its_own_time() {
    let show = format!(".proc show\n        nop\n{WRITE}        nop\n        rtl\n.endproc\n");
    let call = |f: &str| window(&format!("{POLL}        jsl     {f}\n"), &show).worst;
    assert_eq!(call("show"), Some(JSL + NOP + WRITE_CYCLES));
    assert_eq!(call("in_assembly"), Some(JSL + 1000)); // as if it wrote at its end
    assert_eq!(call("dampf_mul16_soft"), None); // the runtime writes no PPU register
    let then = |f: &str| worst(&format!("{POLL}        jsl     {f}\n{WRITE}"));
    assert_eq!(then("dampf_mul16_soft"), Some(JSL + 1000 + WRITE_CYCLES));
    assert_eq!(then("forever"), Some(UNBOUNDED));
}

#[test]
fn only_a_loop_before_the_write_takes_the_bound() {
    let spin = "s:\n        dex\n        bne     s\n";
    assert_eq!(worst(&format!("{POLL}{spin}{WRITE}")), Some(UNBOUNDED));
    assert_eq!(worst(&format!("{POLL}{WRITE}{spin}")), Some(WRITE_CYCLES));
    assert_eq!(worst(&format!("{POLL}s:\n{WRITE}        dex\n        bne     s\n")), Some(UNBOUNDED));
}

#[test]
fn the_longest_way_through_a_jump_table_counts() {
    let body = format!("{POLL}        jmp     (.loword(t),x)\na:\n{WRITE}        rtl\nb:\n        nop\n{WRITE}        rtl\n\
        t:\n        .word   .loword(a), .loword(b)\n");
    let short = body.replace("b:\n        nop\n", "b:\n");
    assert_eq!(worst(&body).zip(worst(&short)).map(|(long, short)| long - short), Some(NOP));
}

#[test]
fn hdma_takes_from_the_room() {
    let room_of = |channels, bytes| room(LineHdma { channels, bytes });
    assert_eq!([room_of(0, 0), room_of(0, 9), room_of(0x02, 1), room_of(0x06, 1)], [158, 158, 116, 100]);
}
