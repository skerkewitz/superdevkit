//! Multiplication, division and remainder by a constant, made cheaper by the optimizer
//! (`passes::strength_reduce`), give what they gave before, for every constant from 0 to 300, the powers of two
//! and their neighbours, at every width. The cases are those of `dampf.mir.StrengthReduceTest`.

mod support;

use dampfr_mir::interpret::Interpreter;
use dampfr_mir::mir::{MType, Module};
use dampfr_mir::optimizer;
use support::*;

const OPS: [&str; 5] = ["mul", "udiv", "urem", "sdiv", "srem"];

fn program(op: &str, ty: &str, c: i64) -> Module {
    parse(&format!("func @_f({ty} %x) -> {ty} {{\nb0_entry:\n    %0 = {op} {ty} %x, {c}\n    ret {ty} %0\n}}\n"))
}

fn check(t: MType, ty: &str, inputs: &[i64], constants: &[i64]) {
    for op in OPS {
        for &c in constants {
            if t.wrap(c) == 0 && op != "mul" {
                continue; // division by zero
            }
            let plain = program(op, ty, t.signed(c));
            let mut reduced = program(op, ty, t.signed(c));
            optimizer::run_verified(&mut reduced, true, &dampfr_mir::pass_limit::PassLimit::none());
            verify(&reduced);
            let mut a = Interpreter::new(&plain, u64::MAX);
            let mut b = Interpreter::new(&reduced, u64::MAX);
            for &x in inputs {
                assert_eq!(a.call("_f", vec![x]), b.call("_f", vec![x]),
                    "{op} {ty} {}, {}:\n{}", t.signed(x), t.signed(c), print(&reduced));
            }
        }
    }
}

fn constants(bits: u32) -> Vec<i64> {
    let mut l: Vec<i64> = (0..=300).collect();
    for k in 0..bits {
        l.extend([1i64 << k, -(1i64 << k), (1i64 << k) - 1]);
    }
    l.extend([-3, -12]);
    l
}

#[test]
fn i8() {
    let all: Vec<i64> = (0..256).collect();
    check(MType::I8, "i8", &all, &constants(8));
}

#[test]
fn i16() {
    let inputs = [0, 1, 2, 3, 7, 8, 100, 255, 256, 1000, 0x7FFF, 0x8000, 0x8001, 0xFFFF, 0xFFFE, 0xFFF0, 0xC000, 12345, 54321];
    check(MType::I16, "i16", &inputs, &constants(16));
}

#[test]
fn i32() {
    let inputs = [0, 1, 2, 3, 7, 8, 100, 0xFFFF, 0x10000, 0x7FFFFFFF, 0x80000000, 0x80000001, 0xFFFFFFFF, 0xFFFFFFF0, 123456789, 3000000000];
    check(MType::I32, "i32", &inputs, &constants(32));
}
