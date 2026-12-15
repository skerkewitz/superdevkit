//! The source files in the assembly: the `.dbg file` lines of the prelude and the names in the
//! `.dbg line` directives, as `dampf.backend.MirCodeGen` writes them.

use std::fs;
use std::time::UNIX_EPOCH;

use crate::lir::{DirectiveKind, LFunction, LItem};

/// The C files that the code's `.dbg line` directives name, in the order they first appear.
#[derive(Default)]
pub struct SourceFiles {
    files: Vec<(String, String)>, // the path as the compiler got it, and the name in the assembly
}

impl SourceFiles {
    /// Gives the files in `f`'s directives the names that `name` makes of their paths.
    pub fn rename(&mut self, f: &mut LFunction, name: &dyn Fn(&str) -> String) {
        for item in f.blocks.iter_mut().flat_map(|b| &mut b.items) {
            let LItem::Directive(d) = item else { continue };
            let d = std::sync::Arc::make_mut(d);
            let [what, file, line] = d.args.as_mut_slice() else { continue };
            if d.kind != DirectiveKind::Dbg || what != "line" {
                continue;
            }
            let path = file.trim_matches('"');
            let known = self.files.iter().position(|(p, _)| p == path).unwrap_or_else(|| {
                self.files.push((path.to_string(), name(path)));
                self.files.len() - 1
            });
            *file = format!("\"{}\"", self.files[known].1);
            d.text = format!("        .dbg    line, {file}, {line}");
        }
    }

    /// A `.dbg file` line for each file, with its size and the time of its last change.
    pub fn directives(&self) -> String {
        self.files.iter().map(|(path, name)| {
            let (size, time) = size_and_time(path);
            format!("        .dbg    file, \"{name}\", {size}, {time}\n")
        }).collect()
    }
}

/// A file's size and the time of its last change in seconds, both 0 if it cannot be read: they only
/// help a debugger notice a changed file.
pub fn size_and_time(path: &str) -> (u64, u64) {
    let Ok(meta) = fs::metadata(path) else { return (0, 0) };
    let time = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    (meta.len(), time)
}
