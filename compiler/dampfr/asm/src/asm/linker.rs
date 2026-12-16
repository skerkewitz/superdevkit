//! Links object files into a LoROM image. Ported from `dampf.asm.Linker` (~265 Java LOC).
//!
//! Bank $80 holds STARTUP, DAMPF_CODE and the initial values of DATA, then its banked segments,
//! and HEADER and VECTORS at $FFC0 and $FFE0; the other banked segments fill banks $81 and up.
//! ZEROPAGE at $0000, BSS from $2000, DATA after it; BSS7F and DATA7F from $7F:0000.
//! The ld65-compatible symbols (`__BSS_RUN__`, `__DATA_LOAD__`, …) are defined here.

use crate::asm::expr::Expr;
use crate::asm::obj::{FixupKind, ObjectFile};
use crate::snes;
use dampfr_frontend::collections::{HashMap, HashSet};

pub const FIRST_BANK: i32 = 0x80;
pub const BANK: i32 = 0x8000;
pub const BSS_SECOND: &str = "BSS7F";
pub const DATA_SECOND: &str = "DATA7F";
const FIXED: &[&str] = &["STARTUP", "DAMPF_CODE", "DATA", "DATA7F"];

/// Where a piece of a segment lies: run address (for labels), load address (for bytes, -1 if
/// not in the ROM).
#[derive(Debug, Clone)]
pub struct Placed {
    /// Which object file this section belongs to (as an index into the `objects` list).
    pub obj_index: usize,
    pub section_name: String,
    pub run: i64,
    pub load: i64,
}

/// Linker output: the ROM bytes + every symbol's address (globals and per-file locals).
#[derive(Debug)]
pub struct Image {
    pub rom: Vec<u8>,
    /// Every exported symbol, in the order of the files, behind the linker's own.
    pub globals: Vec<(String, i64)>,
    /// The symbols of each file.
    pub locals: Vec<HashMap<String, i64>>,
    /// Where each segment's part of a file lies, in the order of the files.
    pub parts: Vec<Placed>,
    /// The files it was linked from.
    pub objects: Vec<ObjectFile>,
}

pub fn sizes(objects: &[ObjectFile]) -> HashMap<String, usize> {
    let mut out: HashMap<String, usize> = HashMap::default();
    for o in objects {
        for s in &o.sections {
            *out.entry(s.name.clone()).or_insert(0) += s.size();
        }
    }
    out
}

/// Keeps section-name order consistent with Java `LinkedHashMap<String, Integer>`: we return
/// the names in first-seen order, but byte-identity only needs the final values.
pub fn ordered_sizes(objects: &[ObjectFile]) -> Vec<(String, usize)> {
    let mut seen: HashSet<String> = HashSet::default();
    let mut out: Vec<(String, usize)> = Vec::new();
    for o in objects {
        for s in &o.sections {
            if seen.insert(s.name.clone()) {
                out.push((s.name.clone(), 0));
            }
        }
    }
    let totals = sizes(objects);
    for (name, size) in &mut out {
        *size = *totals.get(name).unwrap_or(&0);
    }
    out
}

pub fn link(objects: Vec<ObjectFile>, banks: &[Vec<String>]) -> Result<Image, String> {
    let mut linker = Linker::new(objects);
    linker.run(banks)
}

struct Linker {
    objects: Vec<ObjectFile>,
    /// Who exports each global name.
    exporter: HashMap<String, usize>,
    /// Final addresses of globals (export name -> value).
    globals: Vec<(String, i64)>,
    /// Final addresses of every file's local symbols (indexed by object-file index).
    locals: Vec<HashMap<String, i64>>,
    /// Section placements keyed by `(obj_index, section_name)`.
    placed: HashMap<(usize, String), Placed>,
}

impl Linker {
    fn new(objects: Vec<ObjectFile>) -> Self {
        let n = objects.len();
        Self {
            objects,
            exporter: HashMap::default(),
            globals: Vec::new(),
            locals: (0..n).map(|_| HashMap::default()).collect(),
            placed: HashMap::default(),
        }
    }

    fn run(&mut self, banks: &[Vec<String>]) -> Result<Image, String> {
        let sizes = sizes(&self.objects);
        let mut known: HashSet<String> = FIXED.iter().map(|s| s.to_string()).collect();
        known.extend(["HEADER", "VECTORS", "ZEROPAGE", "BSS", BSS_SECOND].iter().map(|s| s.to_string()));
        for bank in banks {
            for s in bank { known.insert(s.clone()); }
        }
        for name in sizes.keys() {
            if !known.contains(name) {
                return Err(format!("the segment {name} has no place in the memory map"));
            }
        }
        let bss = *sizes.get("BSS").unwrap_or(&0) as i64;
        let data = *sizes.get("DATA").unwrap_or(&0) as i64;
        let bss_second = *sizes.get(BSS_SECOND).unwrap_or(&0) as i64;
        let data_second = *sizes.get(DATA_SECOND).unwrap_or(&0) as i64;
        fits(snes::VARIABLE_BANK, (bss + data) as i32)?;
        fits(snes::SECOND_VARIABLE_BANK, (bss_second + data_second) as i32)?;
        let mut count = (banks.len().max(1)).next_power_of_two();
        // count already ≥ banks.len(); but if banks.len() is e.g. 3, next_power_of_two gives 4 (good).
        if count < banks.len() { count = count.next_power_of_two(); }
        let _ = count;  // silence
        // Java's Integer.highestOneBit(n) gives the largest power of two ≤ n; then doubles if < n.
        // Equivalent to next_power_of_two when n is a positive integer.
        let rom_banks = std::cmp::max(1, banks.len()).next_power_of_two();
        let mut rom = vec![0xFFu8; rom_banks * BANK as usize];

        let mut at = address(0, 0);
        let mut data_load: i64 = 0;
        let mut data_second_load: i64 = 0;
        for s in FIXED.iter() {
            let size = *sizes.get(*s).unwrap_or(&0) as i64;
            if *s == "DATA" {
                data_load = at;
                self.place(s, (snes::VARIABLES_START as i64) + bss, at);
            } else if *s == DATA_SECOND {
                data_second_load = at;
                let base = ((snes::SECOND_VARIABLE_BANK as i64) << 16) | (snes::SECOND_VARIABLES_START as i64);
                self.place(s, base + bss_second, at);
            } else {
                self.place(s, at, at);
            }
            at += size;
        }
        for (b, bank_segs) in banks.iter().enumerate() {
            if b > 0 { at = address(b as i32, 0); }
            for s in bank_segs {
                let size = *sizes.get(s).unwrap_or(&0) as i64;
                self.place(s, at, at);
                at += size;
            }
        }
        self.place("HEADER", address(0, 0x7FC0), address(0, 0x7FC0));
        self.place("VECTORS", address(0, 0x7FE0), address(0, 0x7FE0));
        self.place("ZEROPAGE", 0, -1);
        self.place("BSS", snes::VARIABLES_START as i64, -1);
        let base_second = ((snes::SECOND_VARIABLE_BANK as i64) << 16) | (snes::SECOND_VARIABLES_START as i64);
        self.place(BSS_SECOND, base_second, -1);

        self.globals.push(("__BSS_LOAD__".to_string(), snes::VARIABLES_START as i64));
        self.globals.push(("__BSS_RUN__".to_string(), snes::VARIABLES_START as i64));
        self.globals.push(("__BSS_SIZE__".to_string(), bss));
        self.globals.push(("__DATA_LOAD__".to_string(), data_load));
        self.globals.push(("__DATA_RUN__".to_string(), (snes::VARIABLES_START as i64) + bss));
        self.globals.push(("__DATA_SIZE__".to_string(), data));
        if sizes.contains_key(BSS_SECOND) {
            self.globals.push(("__BSS7F_LOAD__".to_string(), base_second));
            self.globals.push(("__BSS7F_RUN__".to_string(), base_second));
            self.globals.push(("__BSS7F_SIZE__".to_string(), bss_second));
        }
        if sizes.contains_key(DATA_SECOND) {
            self.globals.push(("__DATA7F_LOAD__".to_string(), data_second_load));
            self.globals.push(("__DATA7F_RUN__".to_string(), base_second + bss_second));
            self.globals.push(("__DATA7F_SIZE__".to_string(), data_second));
        }

        // Labels first, then equates, as Java does.
        for (oi, obj) in self.objects.iter().enumerate() {
            for export in obj.exports.iter() {
                if self.exporter.insert(export.clone(), oi).is_some() {
                    return Err(format!("'{export}' is exported twice"));
                }
            }
        }
        // Collect label values first.
        for oi in 0..self.objects.len() {
            let mut m: HashMap<String, i64> = HashMap::default();
            let labels: Vec<(String, String, usize)> = self.objects[oi].symbols.iter()
                .filter(|s| s.is_label())
                .map(|s| (s.name.clone(), s.section.clone().unwrap(), s.offset))
                .collect();
            for (name, section, offset) in labels {
                let p = self.placed.get(&(oi, section.clone()))
                    .ok_or_else(|| format!("{}: section {section} not placed", self.objects[oi].name))?;
                m.insert(name, p.run + offset as i64);
            }
            self.locals[oi] = m;
        }
        // Then equates.
        let equates: Vec<(usize, String)> = (0..self.objects.len())
            .flat_map(|oi| {
                self.objects[oi].symbols.iter()
                    .filter(|s| !s.is_label())
                    .map(|s| s.name.clone())
                    .map(move |n| (oi, n))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (oi, n) in equates {
            self.value(oi, &n, &mut HashSet::default())?;
        }
        let exporters: Vec<(String, usize)> = self.objects.iter().enumerate()
            .flat_map(|(oi, obj)| obj.exports.iter().map(move |e| (e.clone(), oi))).collect();
        for (name, oi) in exporters {
            let v = self.value(oi, &name, &mut HashSet::default())?;
            self.globals.push((name, v));
        }

        // Now apply fixups and copy bytes.
        let mut parts = Vec::new();
        for oi in 0..self.objects.len() {
            let section_count = self.objects[oi].sections.len();
            for si in 0..section_count {
                let (s_name, s_bytes, s_fixups, s_reserved) = {
                    let s = &self.objects[oi].sections[si];
                    (s.name.clone(), s.bytes.clone(), s.fixups.clone(), s.reserved)
                };
                let p = self.placed.get(&(oi, s_name.clone()))
                    .ok_or_else(|| format!("{}: section {s_name} not placed", self.objects[oi].name))?
                    .clone();
                parts.push(p.clone());
                let mut bytes = s_bytes.clone();
                for f in &s_fixups {
                    let mut v = f.expr.eval(&mut |n| self.lookup_for(oi, n)).ok_or_else(|| {
                        format!("{}: unresolved symbol in fixup {}", self.objects[oi].name, f.where_)
                    })?;
                    match f.kind {
                        FixupKind::Relative => {
                            let d = v - (p.run + f.offset as i64 + f.size as i64);
                            let lim = 1i64 << (8 * f.size - 1);
                            if d < -lim || d >= lim {
                                return Err(format!("{}: the branch does not reach ({d} bytes)", f.where_));
                            }
                            v = d;
                        }
                        FixupKind::Value => {
                            if f.size == 1 && !f.expr.truncates() && (v < -128 || v > 0xFF) {
                                return Err(format!("{}: the value ${:x} does not fit into a byte", f.where_, v));
                            }
                            if f.size == 2 && !f.expr.truncates() && (v >> 16) == snes::SECOND_VARIABLE_BANK as i64 {
                                return Err(format!("{}: ${:x} is in bank $7F, which a 16-bit address does not reach", f.where_, v));
                            }
                        }
                    }
                    for k in 0..f.size {
                        bytes[f.offset + k] = ((v >> (8 * k)) & 0xFF) as u8;
                    }
                }
                if p.load >= 0 {
                    if s_reserved > 0 {
                        return Err(format!("reserved bytes without contents in {}", s_name));
                    }
                    let off = offset(p.load);
                    rom[off..off + bytes.len()].copy_from_slice(&bytes);
                } else if !bytes.is_empty() {
                    return Err(format!("contents in {s_name}, which is not in the ROM"));
                }
            }
        }

        Ok(Image {
            rom,
            globals: std::mem::take(&mut self.globals),
            locals: std::mem::take(&mut self.locals),
            parts,
            objects: std::mem::take(&mut self.objects),
        })
    }

    fn place(&mut self, segment: &str, mut run: i64, mut load: i64) {
        for (oi, obj) in self.objects.iter().enumerate() {
            if let Some(s) = obj.section(segment) {
                let size = s.size() as i64;
                self.placed.insert((oi, segment.to_string()), Placed {
                    obj_index: oi, section_name: segment.to_string(), run, load,
                });
                run += size;
                if load >= 0 { load += size; }
            }
        }
    }

    fn lookup_for(&self, oi: usize, name: &str) -> Option<i64> {
        if self.objects[oi].has_symbol(name) {
            // Already resolved in locals? (labels went in during run(), equates get computed on demand)
            if let Some(v) = self.locals[oi].get(name) {
                return Some(*v);
            }
            // Equate not yet computed: evaluate it lazily.
            // (Unsafe borrow dance to call `value` mutably from a `&self` context — we need a
            // mut path; for byte-identity this is only reached by the fixup loop, which is
            // the LAST phase, by which time `locals` is complete for labels; the equate
            // recursion here is just a safety net.)
            return None;
        }
        // Global by exporter or synthetic.
        for (gn, gv) in &self.globals {
            if gn == name { return Some(*gv); }
        }
        if let Some(&exp) = self.exporter.get(name) {
            // Lookup in the exporter's local table.
            if let Some(v) = self.locals[exp].get(name) { return Some(*v); }
            for (gn, gv) in &self.globals {
                if gn == name { return Some(*gv); }
            }
        }
        None
    }

    fn value(&mut self, oi: usize, name: &str, path: &mut HashSet<String>) -> Result<i64, String> {
        if let Some(v) = self.locals[oi].get(name) {
            return Ok(*v);
        }
        let key = format!("{}:{}", self.objects[oi].name, name);
        if !path.insert(key.clone()) {
            return Err(format!("'{name}' is defined by itself"));
        }
        let (sym_value_opt, is_label, section_name, offset) = {
            let sym = self.objects[oi].symbol(name)
                .ok_or_else(|| format!("{}: the symbol '{name}' is not defined", self.objects[oi].name))?;
            (sym.value.clone(), sym.is_label(), sym.section.clone(), sym.offset)
        };
        let v = if is_label {
            let p = self.placed.get(&(oi, section_name.clone().unwrap()))
                .ok_or_else(|| format!("{}: section not placed for '{name}'", self.objects[oi].name))?;
            p.run + offset as i64
        } else {
            let e = sym_value_opt.ok_or_else(|| format!("{}: equate '{name}' has no value", self.objects[oi].name))?;
            let obj_syms: HashSet<String> = self.objects[oi].symbols.iter().map(|s| s.name.clone()).collect();
            // Resolve: walk the expression, resolving recursive references via `value` and
            // cross-file references via the global lookup.
            resolve_expr(&e, &mut |n| {
                if obj_syms.contains(n) {
                    self.value(oi, n, path).ok()
                } else {
                    self.lookup_global(oi, n)
                }
            }).ok_or_else(|| format!("{}: cannot resolve '{name}'", self.objects[oi].name))?
        };
        self.locals[oi].insert(name.to_string(), v);
        Ok(v)
    }

    fn lookup_global(&self, oi_from: usize, name: &str) -> Option<i64> {
        for (gn, gv) in &self.globals {
            if gn == name { return Some(*gv); }
        }
        if let Some(&exp) = self.exporter.get(name) {
            if let Some(v) = self.locals[exp].get(name) { return Some(*v); }
        }
        // File-local reference: might also be a defined label/equate in oi_from itself.
        if let Some(v) = self.locals[oi_from].get(name) { return Some(*v); }
        None
    }
}

/// Evaluate `e` using `lookup` (which may itself recursively resolve symbols).
fn resolve_expr<F: FnMut(&str) -> Option<i64>>(e: &Expr, lookup: &mut F) -> Option<i64> {
    e.eval(lookup)
}

fn fits(bank: i32, bytes: i32) -> Result<(), String> {
    let room = snes::variable_bytes(bank);
    if bytes > room {
        return Err(format!("the variables in bank ${:02X} take {} bytes, more than its {}", bank, snes::grouped(bytes.into()),
            snes::grouped(room.into())));
    }
    Ok(())
}

fn address(bank: i32, offset: i32) -> i64 {
    (((FIRST_BANK + bank) as i64) << 16) | 0x8000 | (offset as i64)
}

fn offset(address: i64) -> usize {
    let off = (((address >> 16) as i32) - FIRST_BANK) as i64 * BANK as i64 + (address & 0x7FFF);
    off as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::assembler::assemble;

    #[test]
    fn link_tiny_assembly() {
        let src = concat!(
            "        .export dampf_entry\n",
            "dampf_entry = _main\n",
            "        .segment \"STARTUP\"\n",
            "_main:\n",
            "        rtl\n",
        );
        let obj = assemble("t.s", src, &[]).unwrap();
        let banks: Vec<Vec<String>> = vec![vec![]];
        let image = link(vec![obj], &banks).unwrap();
        // ROM padded to 1 bank = 32KB.
        assert_eq!(image.rom.len(), 0x8000);
        // At offset 0 (bank $80, start of STARTUP), we expect 0x6B (RTL).
        assert_eq!(image.rom[0], 0x6B);
    }
}
