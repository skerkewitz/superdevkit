use super::*;
use crate::mir::{InstrId, ParamId, Value};
use crate::parser::parse;
use crate::range::Range;

/// The block of the hint's check lies before the blocks that stay, so removing it changes
/// their ids: each must still have the ranges of its own conditions afterwards.
#[test]
fn ranges_of_a_block_survive_the_removal_of_the_check() {
    let mut m = parse("\
func @f(i8 %n) -> i8 {
entry:
    %0 = cmp ult i8 %n, 11
    br %0, range, hint
hint:
    unreachable
range:
    %1 = cmp ult i8 %n, 3
    br %1, small, large
small:
    %2 = add i8 %n, 1
    ret i8 %2
large:
    ret i8 %n
}
");
    let ranges = Hints::strip(&mut m).remove(0);
    let f = &m.functions[0];
    let names: Vec<&str> = f.blocks.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["entry", "range", "small", "large"]);
    let n = |b: usize| ranges.at_unsigned(f, &Value::Param(ParamId(0)), BlockId(b)).unwrap();
    assert_eq!(n(0), Range::new(0, 255));
    assert_eq!(n(1), Range::new(0, 10));
    assert_eq!(n(2), Range::new(0, 2));
    assert_eq!(n(3), Range::new(3, 10));
    let add: InstrId = f.blocks[2].instrs[0];
    assert_eq!(ranges.of(f, &Value::Instr(add)), Some(Range::new(1, 3)));
}
