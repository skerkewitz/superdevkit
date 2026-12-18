//! The kit's sound converter in Rust: `sfx.json` and its WAV files to BRR, the S-DSP's sample format, and
//! to the C the game is built with. It is the Java of `superdevkit sfx` (cli/src/main/java/superdevkit/sfx)
//! ported module for module, and gives the same bytes and the same messages (README.md says how that is
//! checked). The studio's server uses it for the BRR Lab, so the Lab plays what the build makes. Beside the
//! effects it reads the songs Krautrecker exports (`krautrecker`, with its zip reader `zip`), which place them.

pub mod bank;
pub mod brr;
pub mod conversion;
pub mod krautrecker;
pub use superdevkit_json as json;
pub mod voice;
pub mod wav;
pub mod zip;
