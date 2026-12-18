//! What the check calls the functions with: the edge values of every parameter, then random ones.
//! Port of the inputs of `dampf.emu.AsmCheck`.

use super::Param;
use dampfr_frontend::java_random::JavaRandom;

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
        return pointer_base + i64::from(random.next_int_below(1024)) - 512;
    }
    p.lo + (random.next_double() * (p.hi - p.lo + 1) as f64) as i64
}

#[cfg(test)]
mod tests;
