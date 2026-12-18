//! The project folder and the paths in it. The studio sees the folder it was started in and what lies
//! below it, never anything above: every path of the API is relative, made of plain names, and what it
//! names (after symbolic links) must lie inside the folder. `.git` is not the studio's: it is neither
//! listed nor read nor written.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use superdevkit_project::toml;

/// The project folder: the one with `superdevkit.toml`, as an absolute path without symbolic links.
#[derive(Debug)]
pub struct Project {
    root: PathBuf,
}

/// Why a path is refused.
#[derive(Debug, PartialEq, Eq)]
pub enum PathError {
    /// not a relative path of plain names
    Invalid(String),
    /// it names something outside the project, or in `.git`
    Outside,
    /// nothing is there
    NotFound,
    /// something is already there
    Exists,
    /// the operation is not possible on the project folder itself
    Root,
    /// the file system refused
    Io(String),
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PathError::Invalid(why) => write!(f, "not a path in the project: {why}"),
            PathError::Outside => write!(f, "outside the project"),
            PathError::NotFound => write!(f, "not found"),
            PathError::Exists => write!(f, "already exists"),
            PathError::Root => write!(f, "not possible on the project folder"),
            PathError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for PathError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::NotFound {
            PathError::NotFound
        } else {
            PathError::Io(e.to_string())
        }
    }
}

/// The name of the file a project is known by.
pub const PROJECT_FILE: &str = "superdevkit.toml";

/// What is never the studio's.
const HIDDEN: &[&str] = &[".git"];

/// The names of a relative path, checked: "" is the project folder, "src/main.c" a file in it. A name
/// may not be empty, `.` or `..`, nor hold a backslash, a colon or NUL (which Windows reads as more
/// than a name).
pub fn names(rel: &str) -> Result<Vec<&str>, PathError> {
    if rel.is_empty() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for name in rel.split('/') {
        if name.is_empty() {
            return Err(PathError::Invalid("an empty name (// or a / at the start or end)".into()));
        }
        if name == "." || name == ".." {
            return Err(PathError::Invalid(format!("'{name}'")));
        }
        if name.contains(['\\', ':', '\0']) {
            return Err(PathError::Invalid(format!("'{name}' holds \\, : or NUL")));
        }
        if HIDDEN.contains(&name) {
            return Err(PathError::Outside);
        }
        names.push(name);
    }
    Ok(names)
}

impl Project {
    /// The project in a folder; an error if the folder has no `superdevkit.toml`.
    pub fn open(folder: &Path) -> Result<Project, String> {
        let root = folder.canonicalize().map_err(|e| format!("{}: {e}", folder.display()))?;
        if !root.join(PROJECT_FILE).is_file() {
            return Err(format!("{} has no {PROJECT_FILE}: the studio opens a project folder", root.display()));
        }
        Ok(Project { root })
    }

    /// The project folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The project's name: `name` of its `superdevkit.toml`, else the folder's name.
    pub fn name(&self) -> String {
        self.table().get("name").and_then(|v| v.as_str()).map(str::to_owned).unwrap_or_else(|| self.folder_name())
    }

    /// The project file's table as the kit's TOML reader reads it, empty when it cannot be read or the kit
    /// does not take it.
    fn table(&self) -> toml::Table {
        std::fs::read_to_string(self.root.join(PROJECT_FILE))
            .ok()
            .and_then(|text| toml::parse(PROJECT_FILE, &text).ok())
            .unwrap_or_default()
    }

    /// The sound effects' file, `sfx` of the project file's `[sound]`, relative to the project folder.
    pub fn sfx_file(&self) -> Option<String> {
        let table = self.table();
        let sfx = table.get("sound")?.get("sfx")?.as_str()?;
        Some(sfx.trim_start_matches("./").to_owned())
    }

    /// The level files of `[levels] maps`, relative to the project folder, each with the name of its
    /// header: its `name`, else the file's name without ".map.json" (Project.java).
    pub fn map_files(&self) -> Vec<(String, String)> {
        let table = self.table();
        let Some(maps) = table.get("levels").and_then(|l| l.get("maps")).and_then(|m| m.as_array()) else {
            return vec![];
        };
        maps.iter()
            .filter_map(|m| {
                let file = m.as_str().or_else(|| m.get("map")?.as_str())?;
                let file = file.trim_start_matches("./").to_owned();
                let name = match m.get("name").and_then(|n| n.as_str()) {
                    Some(n) => n.to_owned(),
                    None => {
                        let last = file.rsplit('/').next().unwrap_or(&file);
                        last.strip_suffix(".map.json").unwrap_or(last).to_owned()
                    }
                };
                Some((file, name))
            })
            .collect()
    }

    /// Whether the game has songs of Krautrecker's (`music` of `[sound]` with a zip), whose driver plays the
    /// effects in the room the songs leave.
    pub fn has_songs(&self) -> bool {
        let table = self.table();
        let tracks = table.get("sound").and_then(|s| s.get("music")).and_then(|m| m.as_array());
        tracks.is_some_and(|tracks| {
            tracks.iter().any(|t| {
                t.get("file").and_then(|f| f.as_str()).is_some_and(|f| f.to_lowercase().ends_with(".zip"))
            })
        })
    }

    /// The folders of the asset files, `folders` of `[assets]`.
    pub fn asset_folders(&self) -> Vec<String> {
        self.strings(self.table().get("assets").and_then(|a| a.get("folders")))
    }

    /// The folders of the game's headers: `include`, else the folders of `sources` (a C file names its
    /// folder), as Project.java's includeDirs has them; relative to the project folder.
    pub fn include_dirs(&self) -> Vec<String> {
        let table = self.table();
        if let Some(include) = table.get("include") {
            return self.strings(Some(include));
        }
        let mut out: Vec<String> = Vec::new();
        for s in self.strings(table.get("sources")) {
            let dir = if s.ends_with(".c") { s.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_owned()) } else { s };
            if !out.contains(&dir) {
                out.push(dir);
            }
        }
        out
    }

    /// The C names of the pictures of `[graphics]`: `name`, else the file's name without ".png".
    pub fn graphic_names(&self) -> Vec<String> {
        let table = self.table();
        let Some(graphics) = table.get("graphics").and_then(|g| g.as_table()) else { return vec![] };
        let mut keys: Vec<&String> = graphics.keys().collect();
        keys.sort();
        let mut out = Vec::new();
        for key in keys {
            for g in graphics[key].as_array().into_iter().flatten() {
                let name = match (g.as_str(), g.get("name").and_then(|n| n.as_str())) {
                    (_, Some(n)) => n.to_owned(),
                    (Some(file), None) => {
                        let last = file.rsplit('/').next().unwrap_or(file);
                        last.strip_suffix(".png").unwrap_or(last).to_owned()
                    }
                    (None, None) => {
                        let Some(file) = g.get("png").and_then(|p| p.as_str()) else { continue };
                        let last = file.rsplit('/').next().unwrap_or(file);
                        last.strip_suffix(".png").unwrap_or(last).to_owned()
                    }
                };
                out.push(name);
            }
        }
        out
    }

    /// The pictures of `[graphics]`, each with its name (its `name`, else the file's name without ".png")
    /// and its file, relative to the project folder.
    pub fn graphic_files(&self) -> Vec<(String, String)> {
        let table = self.table();
        let Some(graphics) = table.get("graphics").and_then(|g| g.as_table()) else { return vec![] };
        let mut keys: Vec<&String> = graphics.keys().collect();
        keys.sort();
        let mut out = Vec::new();
        for key in keys {
            for g in graphics[key].as_array().into_iter().flatten() {
                let Some(file) = g.as_str().or_else(|| g.get("png").and_then(|p| p.as_str())) else { continue };
                let file = file.trim_start_matches("./").to_owned();
                let name = match g.get("name").and_then(|n| n.as_str()) {
                    Some(n) => n.to_owned(),
                    None => {
                        let last = file.rsplit('/').next().unwrap_or(&file);
                        last.strip_suffix(".png").unwrap_or(last).to_owned()
                    }
                };
                out.push((name, file));
            }
        }
        out
    }

    /// The names of the songs of `[sound] music`: `name`, else the file's name without its extension.
    pub fn song_names(&self) -> Vec<String> {
        let table = self.table();
        let Some(music) = table.get("sound").and_then(|s| s.get("music")).and_then(|m| m.as_array()) else { return vec![] };
        music
            .iter()
            .filter_map(|t| {
                if let Some(n) = t.get("name").and_then(|n| n.as_str()) {
                    return Some(n.to_owned());
                }
                let file = t.as_str().or_else(|| t.get("file")?.as_str())?;
                let last = file.rsplit('/').next().unwrap_or(file);
                Some(last.rsplit_once('.').map_or(last, |(n, _)| n).to_owned())
            })
            .collect()
    }

    /// The songs of `[sound] music`, each with its name (its `name`, else the file's name without its
    /// extension) and its file, relative to the project folder.
    pub fn song_files(&self) -> Vec<(String, String)> {
        let table = self.table();
        let Some(music) = table.get("sound").and_then(|s| s.get("music")).and_then(|m| m.as_array()) else { return vec![] };
        music
            .iter()
            .filter_map(|t| {
                let file = t.as_str().or_else(|| t.get("file")?.as_str())?.trim_start_matches("./").to_owned();
                let name = match t.get("name").and_then(|n| n.as_str()) {
                    Some(n) => n.to_owned(),
                    None => {
                        let last = file.rsplit('/').next().unwrap_or(&file);
                        last.rsplit_once('.').map_or(last, |(n, _)| n).to_owned()
                    }
                };
                Some((name, file))
            })
            .collect()
    }

    /// The kit folder `kit` names, relative to the project folder; None without one.
    pub fn kit_folder(&self) -> Option<PathBuf> {
        let kit = self.table().get("kit")?.as_str()?.to_owned();
        Some(self.root.join(kit))
    }

    fn strings(&self, v: Option<&toml::Value>) -> Vec<String> {
        v.and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| x.trim_start_matches("./").trim_end_matches('/').to_owned()).collect())
            .unwrap_or_default()
    }

    /// The name of the project folder.
    pub fn folder_name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// What a relative path names, which must exist and lie inside the project after symbolic links:
    /// the path as given (to remove or rename a link itself) and where it leads (to read or write).
    pub fn existing(&self, rel: &str) -> Result<Existing, PathError> {
        let path = self.join(&names(rel)?);
        let real = path.canonicalize()?;
        if !real.starts_with(&self.root) || is_hidden(&real, &self.root) {
            return Err(PathError::Outside);
        }
        Ok(Existing { path, real })
    }

    /// Where something new goes: the folder it goes into must exist and lie inside the project, and
    /// nothing may be at the place yet.
    pub fn new_entry(&self, rel: &str) -> Result<PathBuf, PathError> {
        let names = names(rel)?;
        let Some((last, parents)) = names.split_last() else {
            return Err(PathError::Root);
        };
        let parent = self.join(parents).canonicalize()?;
        if !parent.starts_with(&self.root) || is_hidden(&parent, &self.root) {
            return Err(PathError::Outside);
        }
        if !parent.is_dir() {
            return Err(PathError::Invalid("its folder is a file".into()));
        }
        let path = parent.join(last);
        if path.symlink_metadata().is_ok() {
            return Err(PathError::Exists);
        }
        Ok(path)
    }

    /// The relative path of a place in the project, with `/` between the names; None outside it.
    pub fn relative(&self, path: &Path) -> Option<String> {
        let rest = path.strip_prefix(&self.root).ok()?;
        let names: Vec<String> = rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        Some(names.join("/"))
    }

    fn join(&self, names: &[&str]) -> PathBuf {
        let mut path = self.root.clone();
        path.extend(names);
        path
    }
}

/// A path that exists in the project.
#[derive(Debug)]
pub struct Existing {
    /// as named, so a symbolic link is the link
    pub path: PathBuf,
    /// after symbolic links
    pub real: PathBuf,
}

impl Existing {
    /// Whether this is the project folder itself.
    pub fn is_root(&self, project: &Project) -> bool {
        self.path == project.root
    }
}

/// Whether a path inside the project lies in a folder the studio leaves alone.
pub fn is_hidden(path: &Path, root: &Path) -> bool {
    path.strip_prefix(root)
        .map(|rest| rest.components().any(|c| HIDDEN.iter().any(|h| c.as_os_str() == *h)))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(PROJECT_FILE), "name = \"demo\"\n").unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        let project = Project::open(dir.path()).unwrap();
        (dir, project)
    }

    #[test]
    fn names_are_plain() {
        assert_eq!(names("").unwrap(), Vec::<&str>::new());
        assert_eq!(names("src/main.c").unwrap(), vec!["src", "main.c"]);
        for bad in ["/etc/passwd", "src/", "src//main.c", "..", "src/../..", "./src", "a\\b", "c:x", "a\0b"] {
            assert!(matches!(names(bad), Err(PathError::Invalid(_))), "{bad:?} was taken");
        }
        assert_eq!(names(".git/config"), Err(PathError::Outside));
        assert_eq!(names("sub/.git"), Err(PathError::Outside));
    }

    #[test]
    fn a_folder_without_project_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Project::open(dir.path()).unwrap_err().contains(PROJECT_FILE));
    }

    #[test]
    fn the_name_comes_from_the_project_file() {
        let (_dir, project) = project();
        assert_eq!(project.name(), "demo");
    }

    #[test]
    fn existing_paths_resolve_inside() {
        let (_dir, project) = project();
        let e = project.existing("src/main.c").unwrap();
        assert!(e.real.ends_with("src/main.c"));
        assert!(project.existing("").unwrap().is_root(&project));
        assert_eq!(project.existing("src/none.c").unwrap_err(), PathError::NotFound);
    }

    #[test]
    fn new_entries_need_a_folder_and_a_free_name() {
        let (_dir, project) = project();
        assert!(project.new_entry("src/new.c").is_ok());
        assert_eq!(project.new_entry("src/main.c").unwrap_err(), PathError::Exists);
        assert_eq!(project.new_entry("none/new.c").unwrap_err(), PathError::NotFound);
        assert!(matches!(project.new_entry("src/main.c/x"), Err(PathError::Invalid(_))));
        assert_eq!(project.new_entry("").unwrap_err(), PathError::Root);
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_may_not_lead_out() {
        let (dir, project) = project();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "x").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("out")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret"), dir.path().join("secret")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("src"), dir.path().join("code")).unwrap();
        assert_eq!(project.existing("out").unwrap_err(), PathError::Outside);
        assert_eq!(project.existing("out/secret").unwrap_err(), PathError::Outside);
        assert_eq!(project.existing("secret").unwrap_err(), PathError::Outside);
        assert_eq!(project.new_entry("out/new").unwrap_err(), PathError::Outside);
        // a link that stays inside is fine
        assert!(project.existing("code/main.c").unwrap().real.ends_with("src/main.c"));
    }

    #[test]
    fn relative_paths_use_slashes() {
        let (_dir, project) = project();
        assert_eq!(project.relative(&project.root().join("src").join("main.c")).as_deref(), Some("src/main.c"));
        assert_eq!(project.relative(Path::new("/elsewhere")), None);
    }
}
