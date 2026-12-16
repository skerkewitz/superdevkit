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
                snes::grouped(total), snes::grouped(first), snes::VARIABLE_BANK, snes::grouped(second),
                snes::SECOND_VARIABLE_BANK),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
