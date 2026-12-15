//! The BRR Lab's API: a sample converted with given settings, and a whole `sfx.json` checked as the build
//! checks it, both with the kit's converter (the crate superdevkit-sfx, the Java of `superdevkit sfx` in
//! Rust). The page plays what it gets; it converts nothing itself.
//!
//! | Request | Does |
//! | --- | --- |
//! | `POST /api/sfx/sample` | `{"file", "rate", "treble", "gain", "trim", "volume"}`: the WAV converted, its sizes, and `played`, the voice as the SNES plays it (base64 of 16-bit samples at 32 kHz) |
//! | `POST /api/sfx/check` | `{"path", "text"}`: the build's errors and lines for the `sfx.json` at `path` (with `text`, for that text rather than the file's), and each effect's sizes |
//!
//! The conversions are kept, keyed by the file's path, length, time and the settings: a check after an
//! edit converts only what changed.

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use superdevkit_sfx::bank::{self, Room};
use superdevkit_sfx::conversion::{self, Settings};
use superdevkit_sfx::{voice, wav};

use crate::AppState;
use crate::paths::{PathError, is_hidden};

/// How many conversions are kept; past that, all are forgotten.
const KEPT: usize = 512;

type Key = (PathBuf, u64, Option<SystemTime>, Settings);

/// The conversions done so far.
#[derive(Default)]
pub struct Conversions {
    kept: Mutex<HashMap<Key, Arc<conversion::Result>>>,
}

impl Conversions {
    /// The file `real` (a path inside the project, after links) converted with `settings`.
    fn convert(&self, real: &FsPath, settings: &Settings) -> std::io::Result<Result<Arc<conversion::Result>, wav::FormatError>> {
        let meta = std::fs::metadata(real)?;
        let key = (real.to_path_buf(), meta.len(), meta.modified().ok(), *settings);
        if let Some(r) = self.kept.lock().expect("conversions").get(&key) {
            return Ok(Ok(r.clone()));
        }
        let bytes = std::fs::read(real)?;
        let w = match wav::read(&bytes) {
            Ok(w) => w,
            Err(e) => return Ok(Err(e)),
        };
        let r = Arc::new(conversion::convert(&w, settings));
        let mut kept = self.kept.lock().expect("conversions");
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(key, r.clone());
        Ok(Ok(r))
    }
}

pub(crate) fn refuse(status: StatusCode, why: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": why.into() }))).into_response()
}

pub(crate) fn path_error(e: PathError) -> Response {
    let status = match e {
        PathError::Invalid(_) | PathError::Root => StatusCode::BAD_REQUEST,
        PathError::Outside => StatusCode::FORBIDDEN,
        PathError::NotFound => StatusCode::NOT_FOUND,
        PathError::Exists => StatusCode::CONFLICT,
        PathError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    refuse(status, e.to_string())
}

/// A sample's settings as sfx.json has them: dB in steps of 0.5.
#[derive(Deserialize)]
pub struct SampleRequest {
    file: String,
    rate: i32,
    treble: f64,
    gain: f64,
    trim: bool,
    volume: i32,
}

#[derive(Serialize)]
pub struct Source {
    rate: i32,
    channels: i32,
    bits: i32,
    float: bool,
    frames: usize,
}

#[derive(Serialize)]
pub struct SampleAnswer {
    source: Source,
    /// the DSP's pitch register, and the rate it plays at
    pitch: i32,
    rate: f64,
    bytes: usize,
    blocks: usize,
    /// how long the library lets the voice play
    frames: i32,
    clipped: i32,
    filters: [i32; 4],
    /// how many 16-bit samples went into the encoder, and how long they last
    samples: usize,
    seconds: f64,
    /// the signal against the error of the BRR in dB, as the lab shows it; None when the BRR is exact
    snr: Option<f64>,
    /// what went into the encoder: base64 of 16-bit samples at `rate`, for the picture of the wave
    input: String,
    /// the voice as the SNES plays it: base64 of 16-bit samples (little end first) at 32 kHz
    played: String,
}

/// Half steps of a number of dB from `min` to `max`, if it is a multiple of 0.5.
fn halves(db: f64, min: i32, max: i32) -> Option<i32> {
    let h = db * 2.0;
    (h.fract() == 0.0 && h >= f64::from(min * 2) && h <= f64::from(max * 2)).then_some(h as i32)
}

pub async fn sample(State(state): State<AppState>, Json(q): Json<SampleRequest>) -> Response {
    let (Some(treble), Some(gain)) = (halves(q.treble, 0, 18), halves(q.gain, -18, 12)) else {
        return refuse(StatusCode::BAD_REQUEST, "treble is 0 to 18 dB, gain -18 to 12, in steps of 0.5");
    };
    if !(2000..=32000).contains(&q.rate) || !(0..=127).contains(&q.volume) {
        return refuse(StatusCode::BAD_REQUEST, "rate is 2000 to 32000, volume 0 to 127");
    }
    let real = match state.project.existing(&q.file) {
        Ok(e) => e.real,
        Err(e) => return path_error(e),
    };
    let settings = Settings { rate: q.rate, treble_half_db: treble, gain_half_db: gain, trim: q.trim };
    let volume = q.volume;
    let work = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&real)?;
        let w = match wav::read(&bytes) {
            Ok(w) => w,
            Err(e) => return Ok(Err(e)),
        };
        let r = state.conversions.convert(&real, &settings)?;
        Ok::<_, std::io::Error>(r.map(|r| answer(&w, &r, volume)))
    });
    match work.await {
        Ok(Ok(Ok(a))) => Json(a).into_response(),
        Ok(Ok(Err(e))) => refuse(StatusCode::UNPROCESSABLE_ENTITY, format!("{}: {e}", q.file)),
        Ok(Err(e)) => path_error(e.into()),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn answer(w: &wav::Wav, r: &conversion::Result, volume: i32) -> SampleAnswer {
    let played = voice::play(&r.brr, r.pitch, volume);
    let blocks = r.brr.len() / 9;
    let decoded = superdevkit_sfx::brr::decode(&r.brr);
    let (mut signal, mut error) = (0f64, 0f64);
    for (k, &x) in r.input.iter().enumerate() {
        signal += f64::from(x) * f64::from(x);
        let e = f64::from(decoded.get(k).copied().unwrap_or(0) - x);
        error += e * e;
    }
    let rate = f64::from(r.pitch) * f64::from(conversion::DSP_RATE) / 4096.0;
    SampleAnswer {
        source: Source { rate: w.rate, channels: w.channels, bits: w.bits, float: w.is_float, frames: w.mono.len() },
        pitch: r.pitch,
        rate,
        bytes: r.brr.len(),
        blocks,
        frames: conversion::frames(blocks as i32, r.pitch),
        clipped: r.clipped,
        filters: r.filters,
        samples: r.samples,
        seconds: r.samples as f64 / rate,
        snr: (error > 0.0).then(|| 10.0 * (signal / error).log10()),
        input: base64(&pcm(r.input.iter().map(|&x| x as i16))),
        played: base64(&pcm(played.into_iter())),
    }
}

#[derive(Deserialize)]
pub struct CheckRequest {
    path: String,
    text: Option<String>,
}

#[derive(Serialize)]
pub struct Effect {
    /// the effect's place in the file
    index: usize,
    bytes: usize,
    pitch: i32,
    frames: i32,
    clipped: i32,
}

#[derive(Serialize)]
pub struct CheckAnswer {
    /// whether the file could be read; if not, nothing was converted and `errors` says why
    read: bool,
    /// the build's messages; empty when it would go on
    errors: Vec<String>,
    /// what the build prints when it makes the C
    lines: Vec<String>,
    /// the active samples' bytes, and the room for them next to the driver
    bytes: usize,
    space: i32,
    entries: usize,
    /// the game has songs of Krautrecker's: their driver leaves less room, which only the build checks
    songs: bool,
    effects: Vec<Effect>,
}

pub async fn check(State(state): State<AppState>, Json(q): Json<CheckRequest>) -> Response {
    let json = match state.project.existing(&q.path) {
        Ok(e) => e.real,
        Err(e) => return path_error(e),
    };
    let text = match q.text {
        Some(t) => t,
        None => match std::fs::read_to_string(&json) {
            Ok(t) => t,
            Err(e) => return path_error(e.into()),
        },
    };
    let songs = state.project.has_songs();
    let work = tokio::task::spawn_blocking(move || check_text(&state, &json, &q.path, &text, songs));
    match work.await {
        Ok(a) => Json(a).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn check_text(state: &AppState, json: &FsPath, where_: &str, text: &str, songs: bool) -> CheckAnswer {
    let room = Room::alone();
    let space = room.to - room.from;
    let mut a = CheckAnswer { read: false, errors: vec![], lines: vec![], bytes: 0, space, entries: room.entries, songs, effects: vec![] };
    let bank = match bank::read(text, where_) {
        Ok(b) => b,
        Err(bank::Failure(errors)) => {
            a.errors = errors;
            return a;
        }
    };
    a.read = true;
    let root = state.project.root().to_path_buf();
    let dir = json.parent().map(FsPath::to_path_buf).unwrap_or_default();
    let (done, errors) = bank::convert_all(&bank, &dir, where_, &room, &mut |file, settings| {
        // a sample's file must lie inside the project, as every path of the API
        let real = file.canonicalize()?;
        if !real.starts_with(&root) || is_hidden(&real, &root) {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "outside the project"));
        }
        Ok(state.conversions.convert(&real, settings)?.map(|r| (*r).clone()))
    });
    a.errors = errors;
    a.bytes = done.iter().map(|c| c.result.brr.len()).sum();
    for c in &done {
        let r = &c.result;
        a.effects.push(Effect {
            index: c.sound,
            bytes: r.brr.len(),
            pitch: r.pitch,
            frames: conversion::frames((r.brr.len() / 9) as i32, r.pitch),
            clipped: r.clipped,
        });
    }
    if a.errors.is_empty() {
        a.lines = bank::report(&bank, &done, &room);
    }
    a
}

/// 16-bit samples as bytes, the little end first.
fn pcm(samples: impl Iterator<Item = i16>) -> Vec<u8> {
    samples.flat_map(i16::to_le_bytes).collect()
}

/// Base64 with padding, as the page's `atob` reads it.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16 | u32::from(*chunk.get(1).unwrap_or(&0)) << 8 | u32::from(*chunk.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn halves_are_steps_of_half_a_db() {
        assert_eq!(halves(2.5, -18, 12), Some(5));
        assert_eq!(halves(-18.0, -18, 12), Some(-36));
        assert_eq!(halves(0.25, -18, 12), None);
        assert_eq!(halves(12.5, -18, 12), None);
    }
}
