//! A byte parameter used only as an index into an array of structs, and in unsigned comparisons, becomes the
//! 16-bit product its callers compute (`passes::index_params`). The case is that of `dampf.mir.IndexParamsTest`.

mod support;

use dampfr_mir::mir::MType;
use dampfr_mir::passes::index_params;
use support::*;

const PROGRAM: &str = "\
global @_d : 368

func @_pair(i8 %i, i8 %j, i8 %k) -> i16 {
b0_entry:
    %0 = zext i8 %i to i16
    %1 = mul i16 %0, 23
    %2 = ptradd @_d, i16 %1
    %3 = load i8 %2
    %4 = zext i8 %j to i16
    %5 = mul i16 %4, 23
    %6 = ptradd @_d, i16 %5
    %7 = load i8 %6
    %8 = cmp ugt i8 %i, %j
    br %8, b1_more, b2_less
b1_more:
    %9 = zext i8 %3 to i16
    %10 = zext i8 %k to i16
    %11 = add i16 %9, %10
    ret i16 %11
b2_less:
    %12 = cmp eq i8 %j, 3
    br %12, b3_three, b4_other
b3_three:
    ret i16 1000
b4_other:
    %13 = zext i8 %7 to i16
    ret i16 %13
}

func @_main(i8 %a, i8 %b) -> i16 {
b0_entry:
    store i8 @_d, 5
    %0 = ptradd @_d, i16 69
    store i8 %0, 9
    %1 = call i16 @_pair(i8 %a, i8 %b, i8 7)
    %2 = call i16 @_pair(i8 %b, i8 3, i8 %a)
    %3 = add i16 %1, %2
    ret i16 %3
}
";

#[test]
fn an_index_parameter_becomes_the_product() {
    let plain = parse(PROGRAM);
    let mut m = parse(PROGRAM);
    assert!(index_params::run(&mut m));
    verify(&m);
    let types: Vec<MType> = function(&mut m, "_pair").params.iter().map(|p| p.ty).collect();
    assert_eq!(vec![MType::I16, MType::I16, MType::I8], types, "i and j scaled, k (added, not an index) a byte still");
    let text = function_text(&m, "_pair");
    assert!(!text.contains("mul"), "{text}");
    assert!(text.contains("cmp ugt i16") && text.contains("cmp eq i16 %j, 69"), "{text}");
    for a in 0..16 {
        for b in 0..16 {
            assert_eq!(call(&plain, "_main", &[a, b], 10_000), call(&m, "_main", &[a, b], 10_000), "a {a}, b {b}");
        }
    }
}
