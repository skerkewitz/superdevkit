//! Where the frames lie after the colouring. The expected bases and sizes are those Java's
//! `MirCodeGen` (`placedBase`, `placedSize`) gives the same programs.

use super::*;
use crate::lir::LOperand;

/// The module of `src` as code is made from it (the MIR optimizer left out), and its ranges.
fn lower(src: &str) -> (Module, Vec<Ranges>) {
    let file = std::rc::Rc::new("t.c".to_string());
    let tokens = dampf_rs::lex::lex(src, file).unwrap_or_else(|e| panic!("lex: {}", e.msg));
    let mut program = dampf_rs::parse::parse(tokens).unwrap_or_else(|e| panic!("parse: {}", e.msg));
    dampf_rs::check::check(&mut program).unwrap_or_else(|e| panic!("check: {}", e.msg));
    let mut module = rust_mir::lower::lower(&program);
    let ranges = mir_prelude::run(&mut module);
    (module, ranges)
}

/// The code of `src` and its placed frames, after [`check_disjoint`].
fn compile(src: &str) -> (Module, ModuleLayout, PlacedFrames) {
    let (module, ranges) = lower(src);
    let layout = ModuleLayout::build(&module, &ranges);
    let (code, placed) = emit_placed(&module, &ranges, &Code::fast()).expect("compiles");
    check_disjoint(&module, &layout, &placed, &code);
    (module, layout, placed)
}

/// Every frame operand of a function lies in its own frame, above the frames of all it calls, or
/// is a parameter of a function it calls and lies exactly there. So no value of a caller, live over
/// a call or not, shares a byte with a callee's frame.
fn check_disjoint(module: &Module, layout: &ModuleLayout, placed: &PlacedFrames, code: &[LFunction]) {
    for (f, lf) in module.functions.iter().zip(code) {
        let frame = placed.of(&f.name);
        let callees = layout.callees.get(&f.name).cloned().unwrap_or_default();
        for c in &callees {
            assert!(frame.base >= placed.of(c).end(), "{} at {frame:?} overlaps {c} at {:?}", f.name, placed.of(c));
        }
        // the owners that name a callee's parameter, with its address
        let mut arguments: HashMap<String, i32> = HashMap::new();
        for c in &callees {
            for pi in 0..module.function(c).unwrap().params.len() {
                let p = CalleeParam { callee: c.clone(), param: ParamId(pi) };
                arguments.insert(format!("c_{c}_p{pi}"), placed.of(c).base + layout.param_offset(&p));
            }
        }
        for (iid, p) in layout.arguments_in_place.get(&f.name).into_iter().flatten() {
            arguments.insert(format!("i{}", iid.0), placed.of(&p.callee).base + layout.param_offset(p));
        }
        for i in lf.instrs() {
            let Some(LOperand::Mem(m)) = i.op() else { continue };
            if !m.frame() {
                continue;
            }
            let owner = i.owner.as_ref().unwrap_or_else(|| panic!("{}: no owner: {}", f.name, m.text()));
            match arguments.get(&owner.key) {
                Some(at) => assert_eq!(m.offset, at + owner.word, "{}: {} {}", f.name, i.mnemonic, m.text()),
                None => assert!(m.offset >= frame.base && m.offset < frame.end(),
                    "{}: {} {} is outside its frame {frame:?}", f.name, i.mnemonic, m.text()),
            }
        }
    }
}

/// `(proposed base, proposed size, placed base, placed size)`.
fn frames(layout: &ModuleLayout, placed: &PlacedFrames, name: &str) -> (i32, i32, i32, i32) {
    let p = placed.of(name);
    (layout.bases[name], layout.frame_sizes[name], p.base, p.size)
}

#[test]
fn caller_lies_above_the_larger_of_two_callees() {
    // `length` needs 2 bytes more than proposed: on the proposed base (14) the caller's `keep`
    // would lie in its frame.
    let (_, layout, placed) = compile("
        typedef unsigned char uint8_t; typedef short int16_t;
        uint8_t g; int16_t r; const char *names[2];
        int16_t low(int16_t x) { return (int16_t)(x & 15); }
        uint8_t length(const char *s) { uint8_t n = 0; while (*s) { s++; n++; } return n; }
        void test_main(void) {
            int16_t keep = r;
            g = length(names[1]);
            r = (int16_t)(low(keep) + keep);
        }");
    assert_eq!(frames(&layout, &placed, "_low"), (0, 10, 0, 10));
    assert_eq!(frames(&layout, &placed, "_length"), (0, 14, 0, 16));
    assert_eq!(frames(&layout, &placed, "_test_main"), (14, 12, 16, 12));
    assert_eq!(placed.total, 28);
}

#[test]
fn shared_callee_is_placed_once_below_all_its_callers() {
    // The module names the callers before the callees.
    let (module, layout, placed) = compile("
        typedef short int16_t;
        void test_main(void);
        int16_t right(int16_t x, int16_t y);
        int16_t r, s;
        int16_t leaf(int16_t x, int16_t y) { return (int16_t)(x + y + s); }
        int16_t left(int16_t x) { int16_t k = (int16_t)(x + s); return (int16_t)(leaf(x, k) + k); }
        int16_t right(int16_t x, int16_t y) { return (int16_t)(leaf(y, x) + x); }
        void test_main(void) {
            int16_t keep = r;
            s = left(keep);
            r = (int16_t)(right(keep, s) + leaf(keep, s) + keep);
        }");
    let names = |order: Vec<usize>| order.into_iter().map(|i| module.functions[i].name.clone()).collect::<Vec<_>>();
    assert_eq!(names((0..4).collect()), ["_test_main", "_right", "_leaf", "_left"]);
    assert_eq!(names(layout.callees_first(&module)), ["_leaf", "_left", "_right", "_test_main"]);
    assert_eq!(frames(&layout, &placed, "_leaf"), (0, 20, 0, 16));
    assert_eq!(frames(&layout, &placed, "_left"), (20, 16, 16, 14));
    assert_eq!(frames(&layout, &placed, "_right"), (20, 18, 16, 16));
    assert_eq!(frames(&layout, &placed, "_test_main"), (38, 16, 32, 16));
}

#[test]
fn frames_move_down_when_a_callee_shrinks() {
    let (_, layout, placed) = compile("
        typedef short int16_t;
        int16_t r;
        int16_t add3(int16_t x, int16_t y, int16_t z) { return (int16_t)(x + y + z); }
        int16_t twice(int16_t x) { return (int16_t)(add3(x, x, r) + x); }
        int16_t outer(int16_t x) { return (int16_t)(twice(x) + x); }
        void test_main(void) {
            int16_t keep = r;
            r = (int16_t)(outer((int16_t)(keep + 5)) + keep);
        }");
    assert_eq!(frames(&layout, &placed, "_add3"), (0, 18, 0, 18));
    assert_eq!(frames(&layout, &placed, "_twice"), (18, 16, 18, 14));
    assert_eq!(frames(&layout, &placed, "_outer"), (34, 16, 32, 14));
    assert_eq!(frames(&layout, &placed, "_test_main"), (50, 12, 46, 12));
}

#[test]
fn value_computed_in_a_callees_parameter_follows_the_callees_frame() {
    // `keep + 70000` is computed straight into `outer`'s second parameter; `leaf` shrinks, so
    // that parameter lies 4 bytes below where selection assumed it.
    let (_, layout, placed) = compile("
        typedef short int16_t; typedef int int32_t;
        int32_t r; int16_t s;
        int16_t leaf(int16_t x, int16_t y) { return (int16_t)(x + y + s); }
        int32_t outer(int16_t n, int32_t x) { return leaf(n, n) + x; }
        void test_main(void) {
            int32_t keep = r;
            r = outer((int16_t)keep, keep + 70000) + keep;
        }");
    let x = CalleeParam { callee: "_outer".into(), param: ParamId(1) };
    assert_eq!(layout.arguments_in_place["_test_main"].values().collect::<Vec<_>>(), [&x]);
    assert_eq!(layout.proposed_param(&x), 22);
    assert_eq!(frames(&layout, &placed, "_outer"), (20, 16, 16, 14));
    assert_eq!(frames(&layout, &placed, "_test_main"), (36, 12, 30, 12));
}

/// A program whose frames end at 7648 bytes ([`snes::MAX_FRAME`]) for an array of 7624.
fn large_frame(array: i32) -> (Module, Vec<Ranges>) {
    lower(&format!("
        typedef unsigned char uint8_t;
        uint8_t g; const char *names[2];
        uint8_t length(const char *s) {{ uint8_t n = 0; while (*s) {{ s++; n++; }} return n; }}
        void test_main(void) {{ uint8_t a[{array}]; a[0] = 1; g = length(names[1]); }}"))
}

#[test]
fn frames_may_reach_the_stack_but_not_into_it() {
    let (module, ranges) = large_frame(7624);
    let (_, placed) = emit_placed(&module, &ranges, &Code::fast()).expect("fits");
    assert_eq!(placed.total, snes::MAX_FRAME);

    // Proposed 7648 bytes, which fit; `length` comes out 2 bytes larger.
    let (module, ranges) = large_frame(7626);
    assert_eq!(ModuleLayout::build(&module, &ranges).proposed_total(), snes::MAX_FRAME);
    for (array, total) in [(7626, 7650), (7628, 7650)] {
        let (module, ranges) = large_frame(array);
        match emit_placed(&module, &ranges, &Code::fast()) {
            Err(CodegenError::Fail(m)) => assert_eq!(m, format!("the frames need {total} bytes, more than 7648")),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("{array} bytes must not fit"),
        }
    }
}
