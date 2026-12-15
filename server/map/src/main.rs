//! `superdevkit-map assets/stage1.map.json NAME out_dir`: what `superdevkit map` does, in Rust. It writes
//! `out_dir/NAME.h`; on an error it prints the message after "error: " and ends with 1.

use std::path::Path;
use std::process::ExitCode;

use superdevkit_map::{Files, convert, is_c_name, root_of};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("usage: superdevkit-map assets/stage1.map.json NAME out_dir");
        return ExitCode::from(2);
    }
    let (file, name, out) = (Path::new(&args[0]), &args[1], Path::new(&args[2]));
    let root = root_of(file);
    // the name is checked before the file is read, as in Java
    let header = if is_c_name(name) {
        std::fs::read(file)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => format!("no such file: {}", file.display()),
                _ => e.to_string(),
            })
            .and_then(|bytes| String::from_utf8(bytes).map_err(|_| "Input length = 1".to_string()))
            .and_then(|text| convert(&text, file, name, Files { root: &root, shown: &root, inside: None }).map_err(|f| f.0))
    } else {
        Err(format!("'{name}' is no C name"))
    };
    let written = header.and_then(|h| {
        std::fs::create_dir_all(out)
            .and_then(|()| write_atomically(&out.join(format!("{name}.h")), &h))
            .map_err(|e| e.to_string())
    });
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}


/// Writes a file beside it and renames it over, so that a build never reads half of it.
fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let temp = path.with_extension("tmp-map");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)
}
