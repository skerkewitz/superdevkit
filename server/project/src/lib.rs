//! A project of the kit: the kit's TOML reader (`toml`), superdevkit.toml read and checked (`project`), and
//! the kit a project builds with (`kit`). The Java of `cli/src/main/java/superdevkit/project` (Toml, Project,
//! Kit), message for message (README.md says how that is checked). The studio's server reads the project
//! file through it; the command will.

pub mod kit;
pub mod project;
pub mod toml;

pub use kit::Kit;
pub use project::{Error, FILE, Graphic, LevelFile, Project, Track, read};
