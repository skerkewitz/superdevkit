//! Which variables live in WRAM's second bank, $7F (ADR-6FVM9QWS). Port of
//! `dampf.backend.VariableBanks`.
//!
//! All of them stay in the data bank, $7E, while they fit there. When they do not, the largest
//! ones go to $7F, one after the other, until the rest fits; a variable that does not fit into
//! what is left of $7F is passed over for the next smaller one. A variable that the assembly of a
//! function names (DAMPF_ASM) stays in $7E, where its 16-bit addresses reach.

use dampfr_frontend::collections::HashSet;

use dampfr_mir::mir::Module;

use crate::snes;

/// The variables do not fit into both banks.
#[derive(Debug, PartialEq)]
pub struct Overflow {
    /// The largest variable left in $7E that found no room in $7F; `None` if only pinned ones are left.
    pub symbol: Option<String>,
    pub message: String,
}

/// The symbols of the variables of `module` that go to bank $7F, in the order they were chosen;
/// an error when they do not fit into both banks. Those in `pinned` stay in $7E.
pub fn second_bank(module: &Module, pinned: &HashSet<String>) -> Result<Vec<String>, Overflow> {
    let first = i64::from(snes::variable_bytes(snes::VARIABLE_BANK));
    let second = i64::from(snes::variable_bytes(snes::SECOND_VARIABLE_BANK));
    let mut room = second;
    let mut largest_left = None;
    let mut items: Vec<(&str, i64)> = module.globals.iter().filter(|g| !g.read_only)
        .map(|g| (g.symbol.as_str(), i64::from(g.size.max(1)))).collect();
    let total: i64 = items.iter().map(|(_, bytes)| bytes).sum();
    let mut left = total;
    let mut out = Vec::new();
    items.sort_by_key(|(_, bytes)| -bytes); // stable: the program's order among equals
    for (symbol, bytes) in items {
        if left <= first {
            break;
        }
        if pinned.contains(symbol) {
            continue;
        }
        if bytes <= room {
            out.push(symbol.to_string());
            room -= bytes;
            left -= bytes;
        } else {
            largest_left.get_or_insert(symbol);
        }
    }
    if left > first {
        return Err(Overflow {
            symbol: largest_left.map(str::to_string),
            message: format!("the variables need {} bytes, more than RAM holds: {} in bank ${:02X} and {} in bank ${:02X}",
                grouped(total), grouped(first), snes::VARIABLE_BANK, grouped(second), snes::SECOND_VARIABLE_BANK),
        });
    }
    Ok(out)
}

/// A number with commas between its thousands.
fn grouped(n: i64) -> String {
    let digits = n.to_string();
    let first = (digits.len() - 1) % 3 + 1;
    let (mut out, mut rest) = (digits[..first].to_string(), &digits[first..]);
    while !rest.is_empty() {
        out = format!("{out},{}", &rest[..3]);
        rest = &rest[3..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dampfr_mir::mir::Global;

    fn module(sizes: &[(&str, i32, bool)]) -> Module {
        let globals = sizes.iter().map(|&(symbol, size, read_only)| Global {
            symbol: symbol.to_string(), size, init: vec![], read_only,
        });
        Module { globals: globals.collect(), ..Module::default() }
    }

    #[test]
    fn all_stay_in_the_data_bank_while_they_fit() {
        // $7E:2000-$FFFE is 57,343 bytes; constant data does not count
        let m = module(&[("_a", 57_000, false), ("_b", 343, false), ("_rom", 30_000, true)]);
        assert_eq!(second_bank(&m, &HashSet::default()), Ok(vec![]));
    }

    #[test]
    fn the_largest_go_first_until_the_rest_fits() {
        let m = module(&[("_near", 2, false), ("_mid", 30_000, false), ("_big", 31_000, false), ("_also", 30_000, false)]);
        assert_eq!(second_bank(&m, &HashSet::default()), Ok(vec!["_big".to_string(), "_mid".to_string()]));
        // what the assembly names stays, however large
        let pinned = HashSet::from_iter(["_big".to_string()]);
        assert_eq!(second_bank(&m, &pinned), Ok(vec!["_mid".to_string(), "_also".to_string()]));
    }

    #[test]
    fn more_than_both_banks_hold_is_an_error() {
        let m = module(&[("_a", 60_000, false), ("_b", 60_000, false), ("_c", 60_000, false)]);
        assert_eq!(second_bank(&m, &HashSet::default()), Err(Overflow {
            symbol: Some("_b".to_string()),
            message: "the variables need 180,000 bytes, more than RAM holds: 57,343 in bank $7E and 65,535 in bank $7F".to_string(),
        }));
    }
}
