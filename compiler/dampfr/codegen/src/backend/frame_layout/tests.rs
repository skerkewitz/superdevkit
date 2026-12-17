use super::*;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{BranchHint, Instr, MType, Op, Value};
use std::sync::Arc;

fn pos() -> SourcePos {
    SourcePos { file: Arc::new("t.c".to_string()), line: 1, col: 1 }
}

fn mk_fn(name: &str) -> Function {
    Function::new(name.to_string(), MType::Void, None)
}

#[test]
fn empty_function_has_zero_size() {
    let mut f = mk_fn("f");
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert_eq!(fl.size, 0);
    assert_eq!(fl.slots_end, 0);
    assert!(fl.fused.is_empty());
    assert!(fl.folded.is_empty());
}

#[test]
fn param_gets_offset_zero() {
    let mut f = mk_fn("f");
    let _p = f.add_param("x".to_string(), MType::I16);
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert_eq!(fl.offset.get(&FrameKey::Param(ParamId(0))), Some(&0));
    assert_eq!(fl.size, 2);
    assert_eq!(fl.slots_end, 2);
}

#[test]
fn slot_follows_params() {
    let mut f = mk_fn("f");
    let _p = f.add_param("x".to_string(), MType::I32);
    let _s = f.add_slot("buf".to_string(), 10);
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert_eq!(fl.offset.get(&FrameKey::Param(ParamId(0))), Some(&0));
    assert_eq!(fl.offset.get(&FrameKey::Slot(SlotId(0))), Some(&4));
    assert_eq!(fl.slots_end, 14);
}

#[test]
fn transparent_cast_is_folded() {
    // c = zext i8 const to i16; the cast has no place of its own.
    let mut f = mk_fn("f");
    let b0 = f.new_block(Some("entry"));
    let src = Value::constant(MType::I8, 7);
    let cast = f.add(b0, Instr {
        op: Op::Cast(CastKind::Zext), ty: MType::I16, ops: vec![src], pos: pos(), block: None,
    });
    // Use cast once so it is not dead-code eliminated later.
    let _add = f.add(b0, Instr {
        op: Op::Bin(BinOp::Add), ty: MType::I16,
        ops: vec![Value::Instr(cast), Value::constant(MType::I16, 1)],
        pos: pos(), block: None,
    });
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert!(fl.folded.contains(&cast));
    assert!(!fl.offset.contains_key(&FrameKey::Instr(cast)));
}

#[test]
fn fused_cmp_used_by_branch_only() {
    let mut f = mk_fn("f");
    let b0 = f.new_block(Some("entry"));
    let b_then = f.new_block(Some("t"));
    let b_else = f.new_block(Some("e"));
    let a = Value::constant(MType::I16, 1);
    let b = Value::constant(MType::I16, 2);
    let cmp = f.add(b0, Instr {
        op: Op::Cmp(dampfr_mir::mir::Pred::Eq), ty: MType::I1,
        ops: vec![a, b], pos: pos(), block: None,
    });
    f.add(b0, Instr {
        op: Op::Branch { if_true: b_then, if_false: b_else, hint: BranchHint::None },
        ty: MType::Void, ops: vec![Value::Instr(cmp)], pos: pos(), block: None,
    });
    f.add(b_then, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    f.add(b_else, Instr { op: Op::Ret, ty: MType::Void, ops: Vec::new(), pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let fl = FrameLayout::new(&f, &ranges);
    assert!(fl.fused.contains(&cmp));
    assert!(!fl.offset.contains_key(&FrameKey::Instr(cmp)));
}

// ------------------------------------------------------------------ steps in memory (Java: MemoryStepsTest)

/// The timer's shape: tested for > 0 (as != 0), counted down, tested for 0. `{between}` comes
/// before the step, `{step}` is the constant added, `{pred}` the test of the result with 0.
const TIMER: &str = "\
global @_g : 1
global @_w : 2
global @_msg : 1
global @_ptr : 4

func @_main() -> void {
b0_entry:
    %0 = load i8 @_g
    %1 = cmp ne i8 %0, 0
    br %1, b1_then, b2_endif
b1_then:
{between}
    %2 = add i8 %0, {step}
    store i8 @_g, %2
    %3 = cmp {pred} i8 %2, 0
    br %3, b3_then, b2_endif
b2_endif:
    ret
b3_then:
    store i8 @_msg, 1
    jump b2_endif
}
";

fn timer(between: &str, step: &str, pred: &str) -> dampfr_mir::mir::Module {
    dampfr_mir::parser::parse(&TIMER.replace("{between}", between).replace("{step}", step).replace("{pred}", pred))
}

fn steps_layout(m: &dampfr_mir::mir::Module) -> FrameLayout {
    let f = m.function("_main").expect("_main");
    FrameLayout::new(f, &Ranges::analyze(f))
}

/// Instruction k of the block named `block` in `_main`.
fn instr_at(m: &dampfr_mir::mir::Module, block: &str, k: usize) -> InstrId {
    let f = m.function("_main").expect("_main");
    f.blocks.iter().find(|b| b.name == block).expect("the block").instrs[k]
}

/// The instructions of the code, without comments, labels and directives ("dec _g").
fn steps_code(m: &dampfr_mir::mir::Module, second_bank: &[&str]) -> Vec<String> {
    use crate::target::master_cycles::Code;
    let code = Code::with_ram_long(false, second_bank.iter().map(|s| s.to_string()));
    let modules = crate::codegen::emit_module(m, "_main", &HashSet::default(), &code,
        &dampfr_mir::context_copies::Contexts::default(), &HashMap::default(), &str::to_string,
        &dampfr_mir::pass_limit::PassLimit::none()).expect("compiles").modules;
    let mut out = Vec::new();
    for line in modules.iter().flat_map(|t| t.lines()) {
        let s = line.split(';').next().unwrap_or("").trim();
        if line.starts_with("        ") && !s.is_empty() && !s.starts_with('.') {
            out.push(s.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    out
}

fn index_of(code: &[String], s: &str) -> usize {
    code.iter().position(|l| l == s).unwrap_or_else(|| panic!("no {s} in {code:?}"))
}

#[test]
fn a_timer_counted_down_is_one_dec_and_its_test_takes_the_flags() {
    let m = timer("", "-1", "eq");
    let l = steps_layout(&m);
    let step = instr_at(&m, "b1_then", 0);
    assert_eq!(l.steps.keys().copied().collect::<Vec<_>>(), vec![step]);
    assert!(l.step_stores.contains(&l.steps[&step]));
    assert!(!l.folded.contains(&instr_at(&m, "b0_entry", 0)), "the load is tested before the step, so it is done");
    let code = steps_code(&m, &[]);
    let dec = index_of(&code, "dec _g");
    assert_eq!(code[dec - 1], "sep #$20", "an i8 in 8 bits");
    assert_eq!(code[dec + 1..dec + 3], ["rep #$20", "bne b2_endif"], "Z of the DEC, no load");
    assert!(!code.iter().any(|l| l == "sta _g"), "{code:?}");
}

#[test]
fn a_step_alone_is_one_inc_and_its_load_is_not_done() {
    let m = dampfr_mir::parser::parse("\
global @_w : 2

func @_main() -> void {
b0_entry:
    %0 = load i16 @_w
    %1 = add i16 %0, 1
    store i16 @_w, %1
    ret
}
");
    let l = steps_layout(&m);
    assert_eq!(l.steps.keys().copied().collect::<Vec<_>>(), vec![instr_at(&m, "b0_entry", 1)]);
    assert!(l.folded.contains(&instr_at(&m, "b0_entry", 0)));
    assert_eq!(steps_code(&m, &[]), ["inc _w", "rtl"]);
}

#[test]
fn the_sign_of_a_byte_is_n_after_the_dec() {
    let m = timer("", "-1", "slt");
    assert_eq!(steps_layout(&m).steps.len(), 1);
    let code = steps_code(&m, &[]);
    let dec = index_of(&code, "dec _g");
    assert_eq!(code[dec + 1..dec + 3], ["rep #$20", "bpl b2_endif"]);
}

#[test]
fn a_variable_reached_long_is_stepped_in_a() {
    let code = steps_code(&timer("", "1", "ne"), &["_g"]);
    let inc = index_of(&code, "inc a");
    assert_eq!(code[inc - 2..inc], ["sep #$20", "lda f:_g"]);
    assert_eq!(code[inc + 1..inc + 4], ["sta f:_g", "rep #$20", "beq b2_endif"]);
}

#[test]
fn a_store_to_another_variable_or_another_byte_may_come_between() {
    assert_eq!(steps_layout(&timer("    store i16 @_w, 5", "-1", "eq")).steps.len(), 1);
    assert_eq!(steps_layout(&timer("    %9 = ptradd @_w, i16 1\n    store i8 %9, 5", "-1", "eq")).steps.len(), 1);
}

#[test]
fn what_may_write_the_variable_between_the_load_and_the_step_keeps_the_load() {
    assert!(steps_layout(&timer("    store i8 @_g, 5", "-1", "eq")).steps.is_empty(), "a store to it");
    assert!(steps_layout(&timer("    %9 = load ptr @_ptr\n    store i8 %9, 5", "-1", "eq")).steps.is_empty(), "through a pointer");
    assert!(steps_layout(&timer("    call void @_main()", "-1", "eq")).steps.is_empty(), "a call");
}

#[test]
fn only_a_step_by_1_of_the_value_loaded_with_a_test_that_the_flags_tell() {
    let changed = |from: &str, to: &str| {
        dampfr_mir::parser::parse(&TIMER.replace(from, to).replace("{between}", "").replace("{step}", "-1").replace("{pred}", "eq"))
    };
    assert!(steps_layout(&timer("", "2", "eq")).steps.is_empty(), "by 2");
    assert!(steps_layout(&timer("", "-1", "ult")).steps.is_empty(), "unsigned order: the carry is not the step's");
    assert!(steps_layout(&changed("i8 %2, 0", "i8 %2, 1")).steps.is_empty(), "against 1");
    assert!(steps_layout(&changed("load i8 @_g", "load volatile i8 @_g")).steps.is_empty(), "a volatile load");
    assert!(steps_layout(&changed("store i8 @_g, %2", "store volatile i8 @_g, %2")).steps.is_empty(), "a volatile store");
    assert!(steps_layout(&changed("store i8 @_msg, 1", "store i8 @_msg, %2")).steps.is_empty(), "the value read again");
}

#[test]
fn a_block_with_two_ways_in_between_keeps_the_load() {
    let m = dampfr_mir::parser::parse("\
global @_g : 1
global @_msg : 1

func @_main() -> void {
b0_entry:
    %0 = load i8 @_g
    %1 = cmp ne i8 %0, 0
    br %1, b1_then, b2_join
b1_then:
    store i8 @_msg, 1
    jump b2_join
b2_join:
    %2 = add i8 %0, -1
    store i8 @_g, %2
    ret
}
");
    assert!(steps_layout(&m).steps.is_empty());
}

#[test]
fn a_phi_copy_before_the_branch_makes_it_load_the_variable_again() {
    let m = dampfr_mir::parser::parse("\
global @_g : 1
global @_msg : 1

func @_main() -> void {
b0_entry:
    %0 = load i8 @_msg
    %1 = load i8 @_g
    %2 = add i8 %1, -1
    store i8 @_g, %2
    %3 = cmp eq i8 %2, 0
    br %3, b1_then, b2_join
b1_then:
    jump b2_join
b2_join:
    %4 = phi i8 [b0_entry, %0], [b1_then, 7]
    store i8 @_msg, %4
    ret
}
");
    assert_eq!(steps_layout(&m).steps.len(), 1);
    let code = steps_code(&m, &[]);
    let dec = index_of(&code, "dec _g");
    assert!(code[dec + 1..].iter().any(|l| l == "lda _g"), "{code:?}");
}

/// An element of @_a at the index @_k holds, counted by `{step}`, stored to `{to}` and tested with
/// `{pred}`; `{between}` comes before the step.
const ELEMENT: &str = "\
global @_k : 2
global @_j : 2
global @_a : 8
global @_msg : 1

func @_main() -> void {
b0_entry:
    %0 = load i16 @_k
    %1 = ptradd @_a, i16 %0
    %2 = load i8 %1
{between}
    %3 = add i8 %2, {step}
    store i8 {to}, %3
    %4 = cmp {pred} i8 %3, 0
    br %4, b1_then, b2_end
b1_then:
    store i8 @_msg, 1
    jump b2_end
b2_end:
    ret
}
";

fn element(between: &str, step: &str, to: &str, pred: &str) -> dampfr_mir::mir::Module {
    dampfr_mir::parser::parse(&ELEMENT.replace("{between}", between).replace("{step}", step)
        .replace("{to}", to).replace("{pred}", pred))
}

#[test]
fn an_element_at_an_index_is_stepped_with_x_and_its_test_takes_the_flags() {
    let m = element("", "-1", "%1", "eq");
    let l = steps_layout(&m);
    assert_eq!(l.steps.len(), 1);
    assert!(l.folded.contains(&instr_at(&m, "b0_entry", 2)), "the element is not loaded");
    let code = steps_code(&m, &[]);
    let dec = index_of(&code, "dec _a,x");
    assert_eq!(code[dec - 2], "ldx _k");
    assert_eq!(code[dec + 1], "bne b2_end", "Z of the DEC");
    assert!(!code.iter().any(|l| l == "lda _a,x"), "{code:?}");
}

#[test]
fn an_element_reached_long_is_stepped_in_a() {
    let code = steps_code(&element("", "1", "%1", "ne"), &["_a"]);
    let inc = index_of(&code, "inc a");
    assert_eq!(code[inc - 1..inc + 2], ["lda f:_a,x", "inc a", "sta f:_a,x"]);
}

#[test]
fn a_store_to_the_array_or_another_index_keeps_the_load() {
    assert_eq!(steps_layout(&element("    store i8 @_msg, 5", "-1", "%1", "eq")).steps.len(), 1, "another variable");
    assert!(steps_layout(&element("    store i8 @_a, 5", "-1", "%1", "eq")).steps.is_empty(), "an element of the array");
    assert!(steps_layout(&element("    %5 = load i16 @_j\n    %6 = ptradd @_a, i16 %5", "-1", "%6", "eq"))
        .steps.is_empty(), "stored at another index");
}

#[test]
fn a_phi_after_the_test_of_an_element_keeps_the_load() {
    let m = dampfr_mir::parser::parse("\
global @_k : 2
global @_a : 8

func @_main() -> i8 {
b0_entry:
    %0 = load i16 @_k
    %1 = ptradd @_a, i16 %0
    %2 = load i8 %1
    %3 = add i8 %2, -1
    store i8 %1, %3
    %4 = cmp eq i8 %3, 0
    br %4, b1_then, b2_end
b1_then:
    jump b2_end
b2_end:
    %5 = phi i8 [b0_entry, 3], [b1_then, 9]
    ret i8 %5
}
");
    assert!(steps_layout(&m).steps.is_empty(), "the copies of the φ could load X, and the element is not loaded again");
}
