//! Paths as Java's `Path` writes them, since they are in messages and in the debug information.

/// `path` without doubled slashes and without one at the end: what `Path.of` makes of it.
pub fn path(path: &str) -> String {
    let names: Vec<&str> = path.split('/').filter(|n| !n.is_empty()).collect();
    format!("{}{}", if path.starts_with('/') { "/" } else { "" }, names.join("/"))
}

/// `path` without `.` and without `..` where a folder stands before it (`Path.normalize`).
pub fn normalized(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for name in path.split('/').filter(|n| !n.is_empty() && *n != ".") {
        if name != ".." {
            out.push(name);
        } else if out.last().is_some_and(|n| *n != "..") {
            out.pop();
        } else if !absolute {
            out.push(name);
        }
    }
    format!("{}{}", if absolute { "/" } else { "" }, out.join("/"))
}

/// `path` seen from `folder`, or itself if it is absolute.
pub fn in_folder(folder: &str, name: &str) -> String {
    if name.starts_with('/') || folder.is_empty() { path(name) } else { path(&format!("{folder}/{name}")) }
}

/// The folder a path is in, if it names one.
pub fn parent(path: &str) -> Option<&str> {
    match path.rfind('/')? {
        0 => Some("/"),
        slash => Some(&path[..slash]),
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn absolute(path: &str) -> String {
    let here = std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().into_owned());
    in_folder(&here, path)
}

/// The way from the folder `from` to `to`, both absolute and normalized (`Path.relativize`).
pub fn relative(from: &str, to: &str) -> String {
    let names = |p| str::split(p, '/').filter(|n: &&str| !n.is_empty()).collect::<Vec<_>>();
    let (from, to) = (names(from), names(to));
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut way = vec![".."; from.len() - common];
    way.extend(&to[common..]);
    way.join("/")
}
