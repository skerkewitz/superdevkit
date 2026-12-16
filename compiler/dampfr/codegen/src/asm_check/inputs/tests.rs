use super::*;

fn param(lo: i64, hi: i64, pointer: bool) -> Param {
    Param { name: "p".to_string(), size: 2, pointer, lo, hi }
}

#[test]
fn every_combination_of_edges_first_while_there_are_few() {
    let params = [param(0, 2, false), param(0, 0, true)];
    let got = arguments(&params, &mut JavaRandom::new(1), 0x7F_8000);
    assert_eq!(got[..6], [[0, 0x7F_8000], [2, 0x7F_8000], [1, 0x7F_8000], [0, 0x7F_8001], [2, 0x7F_8001], [1, 0x7F_8001]]);
    assert_eq!(got.len(), INPUTS);
    assert!(got.iter().all(|a| (0..=2).contains(&a[0]) && (a[1] - 0x7F_8000).abs() <= 512));
}

#[test]
fn side_by_side_when_there_are_many() {
    let params = [param(0, 0xFFFF, false), param(-5, 5, false), param(0, 1, false)];
    let got = arguments(&params, &mut JavaRandom::new(1), 0);
    assert_eq!(got[..4], [[0, -5, 0], [0xFFFF, 5, 1], [1, 0, 0], [0xFFFE, 1, 1]]);
}

#[test]
fn without_parameters_only_the_variables_change() {
    assert_eq!(arguments(&[], &mut JavaRandom::new(1), 0).len(), INPUTS_WITHOUT_PARAMS);
}
