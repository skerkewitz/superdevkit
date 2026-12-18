//! The superdevkit folder a project builds with (ADR-6F3CJZBY and ADR-6F60Z9QJ): the one its superdevkit.toml
//! names with `kit` (working on the kit and a game at once; the kit's own examples name the repository),
//! else the installation the command runs from, whose version must be the one `superdevkit` asks for. A kit
//! folder has the library (lib/) and dampf's headers (include/ in an installation,
//! compiler/dampf/src/main/resources/dampf/include in the repository). The Java of
//! `superdevkit.project.Kit`, message for message, but for the check of an installation's source stamp,
//! which comes with the stamp (SourceStamp) into the command.

use std::path::{Path, PathBuf};

use crate::project::{self, Error, FILE, Project, normalize};

/// A kit folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Kit {
    pub home: PathBuf,
}

impl Kit {
    /// The kit of a project: its `kit`, else `installation` (the folder of the command that runs, None when
    /// it does not know it), which must be of the version the project needs; `version` is that command's.
    pub fn of(p: &Project, installation: Option<&Path>, version: &str) -> Result<Kit, Error> {
        let home = match &p.kit {
            Some(kit) => normalize(&std::path::absolute(p.dir.join(kit)).unwrap_or_else(|_| p.dir.join(kit))),
            None => {
                let Some(home) = installation else {
                    return Err(Error(format!(
                        "this superdevkit does not know its folder (run the installed command, bin/superdevkit), or name a kit in {FILE}: kit = \"path\""
                    )));
                };
                let want = p.version.as_deref().unwrap_or("");
                let ok = if want.split('.').count() == 2 { project::major(version) == want } else { version == want };
                if !ok {
                    return Err(Error(format!(
                        "the project needs superdevkit {want}, this is {version} ({}); install that version, or name a kit folder in {FILE}: kit = \"path\"",
                        home.display()
                    )));
                }
                home.to_path_buf()
            }
        };
        let k = Kit { home };
        if !k.lib().join("include/sdevkit/snes.h").is_file() {
            return Err(Error(format!("no superdevkit at {} (its lib/include/sdevkit/snes.h is missing)", k.home.display())));
        }
        Ok(k)
    }

    pub fn lib(&self) -> PathBuf {
        self.home.join("lib")
    }

    /// dampfr (ADR-6HB5FPXW): the one of `installation` (its bin/), else, in a repository of the kit, the one
    /// Cargo built; dampfr.exe on Windows.
    pub fn dampfr(&self, installation: Option<&Path>, windows: bool) -> Result<PathBuf, String> {
        self.program("dampfr", "compiler/dampfr/target/release", installation, windows)
    }

    /// superdevkit-game, the studio's asset compiler (ADR-6HCWVW94), for a project with [assets]: where
    /// [`Kit::dampfr`] looks, with server/target/release in a repository of the kit.
    pub fn game(&self, installation: Option<&Path>, windows: bool) -> Result<PathBuf, String> {
        self.program("superdevkit-game", "server/target/release", installation, windows)
    }

    /// superdevkit-studio, the studio's server (ADR-6HEFQG2N), which `superdevkit studio` starts: where
    /// [`Kit::game`] looks.
    pub fn studio(&self, installation: Option<&Path>, windows: bool) -> Result<PathBuf, String> {
        self.program("superdevkit-studio", "server/target/release", installation, windows)
    }

    /// A program Cargo builds: in the installation's bin/, else in the repository's `built`; NAME.exe on
    /// Windows.
    fn program(&self, name: &str, built: &str, installation: Option<&Path>, windows: bool) -> Result<PathBuf, String> {
        let program = if windows { format!("{name}.exe") } else { name.to_string() };
        let mut places = Vec::new();
        if let Some(i) = installation {
            places.push(i.join("bin").join(&program));
        }
        if is_repository(&self.home) {
            places.push(self.home.join(built).join(&program));
        }
        if let Some(p) = places.iter().find(|p| p.is_file()) {
            return Ok(p.clone());
        }
        let at = if places.is_empty() {
            String::new()
        } else {
            format!(" at {}", places.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(" or "))
        };
        Err(format!("no {name}{at}: it is built with Cargo (./gradlew installDist in the kit's repository, with Rust installed)"))
    }

    /// dampf's headers (stdint.h, string.h, dampf.h), which the desktop compilers get too.
    pub fn dampf_include(&self) -> PathBuf {
        let installed = self.home.join("include");
        if installed.join("stdint.h").is_file() { installed } else { self.home.join("compiler/dampf/src/main/resources/dampf/include") }
    }
}

/// Whether a kit folder is the kit's repository (SourceStamp.isRepository): it has the sources of dampf and
/// of the command.
pub fn is_repository(home: &Path) -> bool {
    home.join("compiler/dampf/src/main").is_dir() && home.join("cli/src/main").is_dir()
}
