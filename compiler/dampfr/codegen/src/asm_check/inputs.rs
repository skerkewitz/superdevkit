//! What the check calls the functions with: the edge values of every parameter, then random ones.
//! Port of the inputs of `dampf.emu.AsmCheck`.

use super::Param;
use super::java_random::JavaRandom;

/// How many inputs per function; fewer for one without parameters, where only the variables change.
const INPUTS: usize = 256;
const INPUTS_WITHOUT_PARAMS: usize = 64;

/// The arguments of every call. A pointer points near `pointer_base`.
pub fn arguments(params: &[Param], random: &mut JavaRandom, pointer_base: i64) -> Vec<Vec<i64>> {
    if params.is_empty() {
        return vec![vec![]; INPUTS_WITHOUT_PARAMS];
    }
    let edges: Vec<Vec<i64>> = params.iter().map(|p| edges(p, pointer_base)).collect();
    let combinations = edges.iter().fold(1usize, |n, e| n.saturating_mul(e.len()));
    let mut out: Vec<Vec<i64>> = if combinations <= INPUTS / 2 {
        (0..combinations).map(|mut i| edges.iter().map(|e| {
            let value = e[i % e.len()];
            i /= e.len();
            value
        }).collect()).collect()
    } else {
        let longest = edges.iter().map(Vec::len).max().unwrap_or(0);
        (0..longest).map(|i| edges.iter().map(|e| e[i % e.len()]).collect()).collect()
    };
    while out.len() < INPUTS {
        out.push(params.iter().map(|p| random_value(p, random, pointer_base)).collect());
    }
    out
}

fn edges(p: &Param, pointer_base: i64) -> Vec<i64> {
    if p.pointer {
        return vec![pointer_base, pointer_base + 1];
    }
    let (lo, hi) = (p.lo, p.hi);
    let mut out = Vec::new();
    for value in [lo, hi, 0, 1, -1, lo + 1, hi - 1, 0x7F, 0x80, 0xFF, 0x100, 0x7FFF, 0x8000, 0xFFFF, -0x80, -0x8000, (lo + hi) / 2] {
        if (lo..=hi).contains(&value) && !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

fn random_value(p: &Param, random: &mut JavaRandom, pointer_base: i64) -> i64 {
    if p.pointer {
        return pointer_base + i64::from(random.below(1024)) - 512;
    }
    p.lo + (random.double() * (p.hi - p.lo + 1) as f64) as i64
}

#[cfg(test)]
mod tests {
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
}
