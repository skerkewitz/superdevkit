//! One scalar of a global that the tests compare between the PC and the SNES: a variable, an array element or a
//! struct field, with its C expression (`path`) and its place in memory. Pointers are left out (their values are
//! addresses, which differ between PC and SNES), and so are constant objects in ROM. `initial` is its value
//! before the program runs: what a runner reports for a global the ROM leaves out because no reachable code
//! touches it, so the PC's value must still be it. Port of `dampf.exec.Observed`.

use dampfr_frontend::ast::{Init, IntType, Kind, Program, Type};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub path: String,
    pub ty: IntType,
    pub label: String,
    pub offset: i32,
    pub initial: i64,
}

/// The writable globals of a program, every scalar of each, in the order the program declares them.
pub fn of(program: &Program) -> Vec<Observed> {
    let mut out = Vec::new();
    for v in &program.globals {
        if matches!(v.kind, Kind::Global) && !v.read_only {
            let init = program.initial_values.iter().find(|(g, _)| std::sync::Arc::ptr_eq(g, v)).map(|(_, i)| i);
            flatten(program, &v.name, &v.ty, &v.label, 0, init, &mut out);
        }
    }
    out
}

fn flatten(program: &Program, path: &str, ty: &Type, label: &str, offset: i32, init: Option<&Init>, out: &mut Vec<Observed>) {
    let scalar = |ty: IntType, out: &mut Vec<Observed>| {
        let size = (ty.bits / 8) as i32;
        let initial = init.into_iter().flat_map(|i| &i.items)
            .filter(|item| item.address.is_none() && item.offset == offset && item.size == size)
            .map(|item| ty.wrap(item.value)).next_back().unwrap_or(0);
        out.push(Observed { path: path.to_string(), ty, label: label.to_string(), offset, initial });
    };
    match ty {
        Type::Int(i) => scalar(i.clone(), out),
        Type::Enum { display, signed_values } => {
            let bytes = program.enum_sizes.get(display).copied().unwrap_or(4);
            scalar(IntType { bits: (bytes * 8) as u8, signed: *signed_values, plain_char: false }, out);
        }
        Type::Array { element, length } => {
            let size = element_size(program, element);
            for k in 0..*length {
                flatten(program, &format!("{path}[{k}]"), element, label, offset + k * size, init, out);
            }
        }
        Type::Struct { name } => {
            for (field, ty, at) in &program.struct_fields[name] {
                flatten(program, &format!("{path}.{field}"), ty, label, offset + at, init, out);
            }
        }
        Type::Pointer { .. } | Type::Void => {}
    }
}

fn element_size(program: &Program, ty: &Type) -> i32 {
    match ty {
        Type::Int(i) => (i.bits / 8) as i32,
        Type::Enum { display, .. } => program.enum_sizes.get(display).copied().unwrap_or(4),
        Type::Array { element, length } => (*length).max(0) * element_size(program, element),
        Type::Struct { name } => program.struct_sizes[name],
        Type::Pointer { .. } => 4, // bank, address and a zero byte, as dampfr lays them out
        Type::Void => 0,
    }
}
