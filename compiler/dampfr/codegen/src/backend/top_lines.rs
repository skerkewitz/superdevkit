//! Port of `dampf.backend.Timing.topLines`: the C lines where there is most to save.

use dampfr_frontend::collections::HashMap;

use dampfr_mir::analysis::{CountedLoops, Ranges};
use dampfr_mir::mir::Function;

use crate::backend::timing::{UNBOUNDED, add, head_runs, times};
use crate::lir::{LFunction, LItem};

/// One C line's upper-bound contribution to a function's worst case in master cycles: cost per visit
/// times the block's maximum visits (the product of the rounds of all loops that contain it);
/// docs/timing.md.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopLine {
    pub file: String,
    pub line: String,
    pub text: String,
    pub worst: i64,
}

/// The top `n` C lines of a function, the most expensive first, lines that cost the same in the order
/// of the code. The headers in `code` must have their costs ([`crate::backend::line_costs`]). A line in
/// a loop without a bound is left out.
pub fn of(f: &Function, code: &LFunction, ranges: &Ranges, n: usize) -> Vec<TopLine> {
    let mut trips = vec![1i64; f.blocks.len()];
    for l in CountedLoops::find(f) {
        let rounds = head_runs(&l, ranges, f);
        for b in l.blocks() {
            let t = &mut trips[b.0];
            // (wraps as Java's long does)
            *t = if *t >= UNBOUNDED || rounds >= UNBOUNDED { UNBOUNDED } else { t.wrapping_mul(rounds) };
        }
    }
    let trips: HashMap<&str, i64> = f.blocks.iter().map(|b| b.name.as_str()).zip(trips).collect();
    let mut lines: Vec<TopLine> = Vec::new();
    let mut at: HashMap<(String, String), usize> = HashMap::default();
    let mut visits = 1;
    for block in &code.blocks {
        // (a label the code generator added inside a block: the visits of the block before)
        if let Some(t) = block.label().and_then(|l| trips.get(l.name.as_str())) {
            visits = *t;
        }
        for item in &block.items {
            let LItem::SourceLine(header) = item else { continue };
            let (Some(cost), Some((file, line, text))) = (header.cycles, parse(&header.text)) else { continue };
            let cost = if visits >= UNBOUNDED { UNBOUNDED } else { times(visits, i64::from(cost.worst)) };
            let k = *at.entry((file.to_string(), line.to_string())).or_insert_with(|| {
                lines.push(TopLine { file: file.to_string(), line: line.to_string(), text: text.to_string(), worst: 0 });
                lines.len() - 1
            });
            lines[k].worst = add(lines[k].worst, cost);
        }
    }
    lines.retain(|l| l.worst > 0 && l.worst < UNBOUNDED);
    lines.sort_by_key(|l| std::cmp::Reverse(l.worst));
    lines.truncate(n);
    lines
}

/// `; file:line   source text` as file, line and text; `None` if the shape does not match.
fn parse(header: &str) -> Option<(&str, &str, &str)> {
    let (file, rest) = header.strip_prefix("; ")?.split_once(':')?;
    let (line, text) = rest.split_once("   ").unwrap_or((rest, ""));
    line.bytes().all(|b| b.is_ascii_digit()).then_some((file, line, text))
}
