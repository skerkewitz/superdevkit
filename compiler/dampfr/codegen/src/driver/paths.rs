//! Paths as Java's `Path` writes them, since they are in messages and in the debug information: the
//! rules of the frontend's [`dampfr_frontend::paths`], for the system dampfr runs on.

pub use dampfr_frontend::paths::{absolute, compare, file_name, in_folder, is_absolute, normalized, parent, path, relative};
