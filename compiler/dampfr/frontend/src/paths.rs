//! Paths as Java's `Path` writes them on the system dampf runs on, since they are in messages, in the
//! line markers, in `__FILE__` and in the debug information: `UnixPath` on Linux, `WindowsPath` on
//! Windows. Where dampf joins two strings itself (an include folder, `/` and the header's name as
//! written), dampfr does the same and these functions are not involved.
//!
//! Each function takes the [`Style`] it follows, so that the rules of both systems are tested
//! everywhere; the functions without one follow the system dampfr runs on ([`HOST`]).

use std::cmp::Ordering;

/// Whose rules: Java's `UnixPath` or its `WindowsPath`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Unix,
    Windows,
}

/// The rules of the system dampfr runs on.
pub const HOST: Style = if cfg!(windows) { Style::Windows } else { Style::Unix };

/// A path taken apart as Java parses it: the root as `toString` writes it, then the names.
struct Parsed<'a> {
    root: String,
    names: Vec<&'a str>,
}

impl Style {
    fn is_separator(self, c: char) -> bool {
        c == '/' || self == Style::Windows && c == '\\'
    }

    fn separator(self) -> &'static str {
        match self {
            Style::Unix => "/",
            Style::Windows => "\\",
        }
    }

    /// The root and the names. On Windows the root is `C:\` (absolute), `C:` (relative to that
    /// drive's folder), `\` (relative to the drive's root) or `\\server\share\` (`WindowsPathParser`).
    fn parse<'a>(self, path: &'a str) -> Parsed<'a> {
        let names = |rest: &'a str| rest.split(|c| self.is_separator(c)).filter(|n| !n.is_empty()).collect();
        if self == Style::Unix {
            let root = if path.starts_with('/') { "/" } else { "" };
            return Parsed { root: root.to_string(), names: names(path) };
        }
        let c: Vec<char> = path.chars().take(3).collect();
        let slash = |i: usize| c.get(i).is_some_and(|&x| self.is_separator(x));
        if slash(0) && slash(1) {
            // \\server\share\: the two names after the slashes belong to the root
            let mut parts = path[2..].splitn(3, |x| self.is_separator(x));
            let server = parts.next().unwrap_or("");
            let share = parts.next().unwrap_or("");
            return Parsed { root: format!("\\\\{server}\\{share}\\"), names: names(parts.next().unwrap_or("")) };
        }
        if c.first().is_some_and(char::is_ascii_alphabetic) && c.get(1) == Some(&':') {
            let drive = &path[..2];
            return if slash(2) {
                Parsed { root: format!("{drive}\\"), names: names(&path[3..]) }
            } else {
                Parsed { root: drive.to_string(), names: names(&path[2..]) }
            };
        }
        if slash(0) {
            return Parsed { root: "\\".to_string(), names: names(path) };
        }
        Parsed { root: String::new(), names: names(path) }
    }

    fn text(self, root: &str, names: &[&str]) -> String {
        format!("{root}{}", names.join(self.separator()))
    }

    /// What `Path.of(path).toString()` gives: no doubled separator and none at the end; on Windows
    /// every separator a backslash.
    pub fn path(self, path: &str) -> String {
        let p = self.parse(path);
        self.text(&p.root, &p.names)
    }

    /// `Path.isAbsolute`: from the root, on Windows with the drive or the server.
    pub fn is_absolute(self, path: &str) -> bool {
        let root = self.parse(path).root;
        match self {
            Style::Unix => root == "/",
            Style::Windows => root.len() > 1 && root.ends_with('\\'),
        }
    }

    /// `Path.normalize`: without `.` and without `..` where a name stands before it; a `..` right
    /// after the root goes too, except on Windows after a drive without a backslash (`C:..`).
    pub fn normalized(self, path: &str) -> String {
        let p = self.parse(path);
        let drops_up = self.is_absolute(path) || p.root == "\\";
        let mut out: Vec<&str> = Vec::new();
        for name in p.names {
            match name {
                "." => {}
                ".." if out.last().is_some_and(|n| *n != "..") => {
                    out.pop();
                }
                ".." if out.is_empty() && drops_up => {}
                _ => out.push(name),
            }
        }
        self.text(&p.root, &out)
    }

    /// `folder.resolve(name)`: `name` itself where it is absolute (`WindowsPath.resolve`).
    pub fn in_folder(self, folder: &str, name: &str) -> String {
        let folder = self.path(folder);
        let other = self.parse(name);
        let name = self.text(&other.root, &other.names);
        if name.is_empty() {
            return folder;
        }
        if self.is_absolute(&name) {
            return name;
        }
        let root = self.parse(&folder).root;
        let joined = |rest: &str| {
            if folder.is_empty() || folder.ends_with(self.separator()) || root.len() == folder.len() {
                format!("{folder}{rest}")
            } else {
                format!("{folder}{}{rest}", self.separator())
            }
        };
        match other.root.as_str() {
            "" => joined(&name),
            // \x on Windows: on the folder's drive
            "\\" if root.ends_with('\\') => format!("{root}{}", &name[1..]),
            "\\" => format!("{root}{name}"),
            // C:x on Windows: in the folder if it is on that drive
            drive if root.ends_with('\\') && root[..root.len() - 1].eq_ignore_ascii_case(drive) => joined(&name[drive.len()..]),
            _ => name,
        }
    }

    /// `Path.getParent`: the path without its last name, the root where only the root is left;
    /// `None` for a root or a single name without one.
    pub fn parent(self, path: &str) -> Option<String> {
        let p = self.parse(path);
        match p.names.split_last() {
            None => None,
            Some((_, [])) if p.root.is_empty() => None,
            Some((_, rest)) => Some(self.text(&p.root, rest)),
        }
    }

    /// `Path.getFileName`: the last name, or the path itself where it has none.
    pub fn file_name(self, path: &str) -> &str {
        self.parse(path).names.last().copied().unwrap_or(path)
    }

    /// `path.toAbsolutePath()` where the current folder is `here`.
    pub fn absolute_in(self, here: &str, path: &str) -> String {
        if self.is_absolute(path) { self.path(path) } else { self.in_folder(here, path) }
    }

    /// `from.relativize(to)` for two absolute, normalized paths: on Windows the names are compared
    /// without regard to case, as `WindowsPath.equals` compares them. Where the roots differ, Java
    /// throws; dampfr takes `to` as it is.
    pub fn relative(self, from: &str, to: &str) -> String {
        let (from, to_parsed) = (self.parse(from), self.parse(to));
        if !self.same_name(&from.root, &to_parsed.root) {
            return self.path(to);
        }
        let common = from.names.iter().zip(&to_parsed.names).take_while(|(a, b)| self.same_name(a, b)).count();
        let mut way = vec![".."; from.names.len() - common];
        way.extend(&to_parsed.names[common..]);
        way.join(self.separator())
    }

    fn same_name(self, a: &str, b: &str) -> bool {
        match self {
            Style::Unix => a == b,
            Style::Windows => a.chars().flat_map(char::to_uppercase).eq(b.chars().flat_map(char::to_uppercase)),
        }
    }

    /// `Path.compareTo`, the order in which dampf takes a folder's files: on Windows without regard to
    /// case (`WindowsPath.compareTo`), on Linux by the bytes.
    pub fn compare(self, a: &str, b: &str) -> Ordering {
        match self {
            Style::Unix => a.as_bytes().cmp(b.as_bytes()),
            Style::Windows => {
                let upper = |s: &str| s.chars().map(|c| c.to_uppercase().next().unwrap_or(c)).collect::<Vec<_>>();
                upper(a).cmp(&upper(b))
            }
        }
    }

    /// `path.toAbsolutePath().normalize().startsWith(folder.toAbsolutePath().normalize())`: whether
    /// the file is in the folder, name by name (on Windows without regard to case).
    pub fn starts_with(self, here: &str, path: &str, folder: &str) -> bool {
        let (path, folder) = (self.normalized(&self.absolute_in(here, path)), self.normalized(&self.absolute_in(here, folder)));
        let (path, folder) = (self.parse(&path), self.parse(&folder));
        self.same_name(&path.root, &folder.root) && folder.names.len() <= path.names.len()
            && folder.names.iter().zip(&path.names).all(|(a, b)| self.same_name(a, b))
    }

    /// The same for every way to write a file's path: absolute, normalized and, on Windows, in
    /// capitals (`#pragma once`, which compares paths as Java's `equals` does).
    pub fn key(self, here: &str, path: &str) -> String {
        let key = self.normalized(&self.absolute_in(here, path));
        match self {
            Style::Unix => key,
            Style::Windows => key.to_uppercase(),
        }
    }
}

/// The folder dampfr runs in, as Java's `user.dir` names it (it does not change while dampfr runs).
fn here() -> &'static str {
    static HERE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HERE.get_or_init(|| std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().into_owned()))
}

/// [`Style::path`] on this system.
pub fn path(path: &str) -> String {
    HOST.path(path)
}

/// [`Style::is_absolute`] on this system.
pub fn is_absolute(path: &str) -> bool {
    HOST.is_absolute(path)
}

/// [`Style::normalized`] on this system.
pub fn normalized(path: &str) -> String {
    HOST.normalized(path)
}

/// [`Style::in_folder`] on this system.
pub fn in_folder(folder: &str, name: &str) -> String {
    HOST.in_folder(folder, name)
}

/// [`Style::parent`] on this system.
pub fn parent(path: &str) -> Option<String> {
    HOST.parent(path)
}

/// [`Style::file_name`] on this system.
pub fn file_name(path: &str) -> &str {
    HOST.file_name(path)
}

/// [`Style::absolute_in`] the folder dampfr runs in.
pub fn absolute(path: &str) -> String {
    HOST.absolute_in(here(), path)
}

/// [`Style::relative`] on this system.
pub fn relative(from: &str, to: &str) -> String {
    HOST.relative(from, to)
}

/// [`Style::compare`] on this system.
pub fn compare(a: &str, b: &str) -> Ordering {
    HOST.compare(a, b)
}

/// [`Style::key`] in the folder dampfr runs in.
pub fn key(path: &str) -> String {
    HOST.key(here(), path)
}

/// [`Style::starts_with`] in the folder dampfr runs in.
pub fn starts_with(path: &str, folder: &str) -> bool {
    HOST.starts_with(here(), path, folder)
}

#[cfg(test)]
mod tests {
    use super::Style::{Unix, Windows};

    #[test]
    fn unix_paths_are_javas() {
        assert_eq!(Unix.path("a//b/"), "a/b");
        assert_eq!(Unix.path("./a/../b"), "./a/../b");
        assert_eq!(Unix.path("a\\b"), "a\\b");
        assert_eq!(Unix.normalized("/x/./a/../../b/"), "/b");
        assert_eq!(Unix.normalized("/../a"), "/a");
        assert_eq!(Unix.normalized("../a/../../b"), "../../b");
        assert!(Unix.is_absolute("/a") && !Unix.is_absolute("a") && !Unix.is_absolute("C:\\a"));
        assert_eq!(Unix.in_folder("/x/y", "a.c"), "/x/y/a.c");
        assert_eq!(Unix.in_folder("/", "a.c"), "/a.c");
        assert_eq!(Unix.in_folder("", "a.c"), "a.c");
        assert_eq!(Unix.in_folder("/x", "/a.c"), "/a.c");
        assert_eq!(Unix.parent("/x/a.c").as_deref(), Some("/x"));
        assert_eq!(Unix.parent("/a.c").as_deref(), Some("/"));
        assert_eq!(Unix.parent("a.c"), None);
        assert_eq!(Unix.parent("/"), None);
        assert_eq!(Unix.file_name("/x/a.c"), "a.c");
        assert_eq!(Unix.absolute_in("/w", "src/../a.c"), "/w/src/../a.c");
        assert_eq!(Unix.relative("/x/build/snes", "/x/src/a.c"), "../../src/a.c");
        assert_eq!(Unix.relative("/x", "/x/a.c"), "a.c");
        assert_eq!(Unix.relative("/x/Build", "/x/build/a.c"), "../build/a.c");
        assert_eq!(Unix.compare("B.c", "a.c"), std::cmp::Ordering::Less);
        assert_eq!(Unix.key("/w", "./src/../A.h"), "/w/A.h");
        assert!(Unix.starts_with("/w", "inc/./stdint.h", "/w/inc") && Unix.starts_with("/w", "/w/inc/x/../y.h", "inc/"));
        assert!(!Unix.starts_with("/w", "/w/include/y.h", "/w/inc") && !Unix.starts_with("/w", "/w/Inc/y.h", "/w/inc"));
    }

    #[test]
    fn windows_paths_are_javas() {
        // both separators, one backslash between names, none at the end; the drive as written
        assert_eq!(Windows.path("C:/kit//lib/"), "C:\\kit\\lib");
        assert_eq!(Windows.path("c:\\kit\\lib\\include/sdevkit/snes.h"), "c:\\kit\\lib\\include\\sdevkit\\snes.h");
        assert_eq!(Windows.path("C:/"), "C:\\");
        assert_eq!(Windows.path("C:a/b"), "C:a\\b");
        assert_eq!(Windows.path("/a/b"), "\\a\\b");
        assert_eq!(Windows.path("//server/share/a"), "\\\\server\\share\\a");
        assert_eq!(Windows.path("src/a.c"), "src\\a.c");
        assert!(Windows.is_absolute("C:\\a") && Windows.is_absolute("C:/") && Windows.is_absolute("\\\\s\\x\\a"));
        assert!(!Windows.is_absolute("\\a") && !Windows.is_absolute("C:a") && !Windows.is_absolute("a"));
        assert!(!Windows.is_absolute("/a"));

        assert_eq!(Windows.normalized("C:\\x\\.\\a\\..\\..\\b\\"), "C:\\b");
        assert_eq!(Windows.normalized("C:\\..\\a"), "C:\\a");
        assert_eq!(Windows.normalized("\\..\\a"), "\\a");
        assert_eq!(Windows.normalized("C:..\\a"), "C:..\\a");
        assert_eq!(Windows.normalized("..\\a\\..\\..\\b"), "..\\..\\b");
        assert_eq!(Windows.normalized("C:/kit/examples/hello/../../lib"), "C:\\kit\\lib");

        assert_eq!(Windows.in_folder("C:\\x\\y", "a.c"), "C:\\x\\y\\a.c");
        assert_eq!(Windows.in_folder("C:\\x", "sub/a.s"), "C:\\x\\sub\\a.s");
        assert_eq!(Windows.in_folder("C:\\", "a.c"), "C:\\a.c");
        assert_eq!(Windows.in_folder("C:", "a.c"), "C:a.c");
        assert_eq!(Windows.in_folder("", "a.c"), "a.c");
        assert_eq!(Windows.in_folder("C:\\x", "D:\\a.c"), "D:\\a.c");
        assert_eq!(Windows.in_folder("C:\\x", "\\a.c"), "C:\\a.c");
        assert_eq!(Windows.in_folder("C:\\x", "c:a.c"), "C:\\x\\a.c");
        assert_eq!(Windows.in_folder("C:\\x", "D:a.c"), "D:a.c");
        assert_eq!(Windows.in_folder("\\\\s\\x\\y", "a.c"), "\\\\s\\x\\y\\a.c");
        assert_eq!(Windows.in_folder("\\\\s\\x\\", "\\a.c"), "\\\\s\\x\\a.c");

        assert_eq!(Windows.parent("C:\\x\\a.c").as_deref(), Some("C:\\x"));
        assert_eq!(Windows.parent("C:\\a.c").as_deref(), Some("C:\\"));
        assert_eq!(Windows.parent("C:a.c").as_deref(), Some("C:"));
        assert_eq!(Windows.parent("\\a.c").as_deref(), Some("\\"));
        assert_eq!(Windows.parent("C:/x/a.c").as_deref(), Some("C:\\x"));
        assert_eq!(Windows.parent("a.c"), None);
        assert_eq!(Windows.parent("C:\\"), None);
        assert_eq!(Windows.file_name("C:\\x/a.c"), "a.c");
        assert_eq!(Windows.file_name("x\\hello.sfc"), "hello.sfc");

        assert_eq!(Windows.absolute_in("C:\\w", "src\\a.c"), "C:\\w\\src\\a.c");
        assert_eq!(Windows.absolute_in("C:\\w", "\\src\\a.c"), "C:\\src\\a.c");
        assert_eq!(Windows.absolute_in("C:\\w", "D:/a.c"), "D:\\a.c");

        assert_eq!(Windows.relative("C:\\x\\build\\snes", "C:\\x\\src\\a.c"), "..\\..\\src\\a.c");
        assert_eq!(Windows.relative("C:\\x", "C:\\x\\a.c"), "a.c");
        assert_eq!(Windows.relative("c:\\X\\Build", "C:\\x\\build\\a.c"), "a.c");
        assert_eq!(Windows.relative("C:\\x\\build", "D:\\lib\\a.c"), "D:\\lib\\a.c");

        assert_eq!(Windows.compare("B.c", "a.c"), std::cmp::Ordering::Greater);
        assert_eq!(Windows.compare("a.c", "A.c"), std::cmp::Ordering::Equal);
        assert_eq!(Windows.key("C:\\w", ".\\src\\..\\a.h"), Windows.key("c:\\W", "A.H"));
        assert!(Windows.starts_with("C:\\w", "inc/stdint.h", "c:\\W\\Inc") && !Windows.starts_with("C:\\w", "D:\\w\\inc\\a.h", "inc"));
    }
}
