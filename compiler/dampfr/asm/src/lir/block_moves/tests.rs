use super::*;
use crate::lir::{parser, LUnit};

fn moves(text: &str) -> Vec<i64> {
    let unit: LUnit = parser::parse(&format!(".proc f\n{text}\n.endproc\n")).expect("parses");
    let f = unit.items.iter().find_map(|i| if let LItem::Function(f) = i { Some(f) } else { None }).expect("a function");
    let mut m: Vec<_> = bytes(f).into_iter().collect();
    m.sort();
    m.into_iter().map(|(_, n)| n).collect()
}

#[test]
fn a_constant_in_a_is_the_length() {
    assert_eq!(moves("        lda #$0027\n        mvn #$7E,#$7E"), [40]);
}

#[test]
fn a_low_byte_keeps_the_high_byte_and_a_move_leaves_ffff() {
    assert_eq!(moves("        lda #$0107\n        sep #$20\n        .a8\n        lda #$09\n        .a16\n        mvn #$7E,#$7E"), [0x10A]);
    assert_eq!(moves("        lda #$0007\n        mvn #$7E,#$7E\n        mvn #$7E,#$7E"), [8, 0x10000]);
}

#[test]
fn what_a_variable_or_two_ways_bring_is_not_known() {
    assert!(moves("        lda _n\n        mvn #$7E,#$7E").is_empty());
    assert!(moves("        lda #$0007\n        bcc x\n        lda #$0009\nx:\n        mvn #$7E,#$7E").is_empty());
}
