//! A long loop's count of head runs, and the cycles of a C line. The cases are those of `dampf.backend.TimingTest`.

use dampfr_codegen::backend::{line_costs, timing};
use dampfr_codegen::lir::{parser, Cycles, LFunction, LItem};
use dampfr_codegen::target::master_cycles::Code;
use dampfr_mir::analysis::counted_loops::CountedLoops;
use dampfr_mir::analysis::ranges::Ranges;

#[test]
fn a_loop_longer_than_the_widening_limit_is_bounded() {
    let module = dampfr_mir::parser::parse("global @_a : 1536

func @_clear() -> void {
b0_entry:
    jump b1_for
b1_for:
    %0 = phi i16 [b0_entry, 0], [b2_body, %4]
    %1 = cmp ult i16 %0, 768
    br %1, b2_body, b3_end
b2_body:
    %2 = shl i16 %0, 1
    %3 = ptradd @_a, i16 %2
    store i16 %3, 0
    %4 = add i16 %0, 1
    jump b1_for
b3_end:
    ret
}
");
    let f = module.function("_clear").unwrap();
    assert_eq!(timing::head_runs(&CountedLoops::find(f)[0], &Ranges::analyze(f), f), 769);
}

/// The function of this LIR with its lines' costs, and the cycles of its first C line.
fn first_line(text: &str) -> Option<Cycles> {
    let mut f: LFunction = parser::parse(text).expect("the LIR parses").functions().next().unwrap().clone();
    line_costs::set(&mut f, &Code::fast());
    f.blocks.iter().flat_map(|b| &b.items).find_map(|i| match i {
        LItem::SourceLine(line) => Some(line.cycles),
        _ => None,
    }).expect("a C line")
}

#[test]
fn a_branch_line_gets_best_not_taken_and_worst_taken() {
    // if (x) return; — the beq's target is on the next C line, so the branch line's span has no label inside it and
    // the cost is well-defined
    let r = first_line(".proc f
; a.c:3   if (x) return;
        lda     z:_x
        beq     cont
        rtl
; a.c:4   y++;
cont:
        inc     z:_y
        rtl
.endproc
").expect("a cost");
    // a conditional branch costs 12 mc not taken and 18 taken, so the branch line's best case is 6 mc cheaper than
    // its worst case, whatever the other instructions add
    assert_eq!(r.best + 6, r.worst, "{r:?}");
}

#[test]
fn a_line_with_a_label_gets_no_cost() {
    assert_eq!(first_line(".proc f
; a.c:3   do { y++; } while (--x);
:
        inc     z:_y
        dec     z:_x
        bne     :-
        rtl
.endproc
"), None);
}

/// The cycles of the only C line of this code.
fn line(code: &str) -> Option<Cycles> {
    first_line(&format!(".proc f\n; a.c:3   b = a;\n{code}        rtl\n.endproc\n"))
}

fn exactly(mc: u32) -> Option<Cycles> { Some(Cycles { best: mc, worst: mc, calls: false }) }

#[test]
fn a_block_move_costs_its_cycles_for_every_byte() {
    let rest = line("        lda #$0027\n").unwrap().worst;
    assert_eq!(line("        lda #$0027\n        mvn #$7E,#$7E\n"), exactly(rest + 40 * 46));
    // out of constant data in FastROM one of the two accesses is faster
    assert_eq!(line("        lda #$0027\n        mvn #^_table,#$7E\n"), exactly(rest + 40 * 44));
}

#[test]
fn a_block_move_of_unknown_length_has_no_worst_case() {
    assert_eq!(line("        lda _n\n        mvn #$7E,#$7E\n"), None);
}
