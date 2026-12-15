//! The BRR Lab's API (sound.rs): a sample converted, a bank checked, with the kit's converter; and what it
//! refuses. The music example's effects are the samples.

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use superdevkit_studio::{AppState, Project, app};
use tower::ServiceExt;

const PORT: u16 = 7777;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";

/// A project with the music example's sfx.json and WAVs, and a WAV outside it.
fn project() -> tempfile::TempDir {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/music/assets/sfx");
    let top = tempfile::tempdir().unwrap();
    let dir = top.path().join("game");
    std::fs::create_dir_all(dir.join("assets/sfx")).unwrap();
    std::fs::write(
        dir.join("superdevkit.toml"),
        "name = \"demo\"\n[sound]\nsfx = \"assets/sfx/sfx.json\"\nmusic = [{ file = \"assets/song.zip\", name = \"song\" }]\n",
    )
    .unwrap();
    for f in ["sfx.json", "gem.wav", "land.wav"] {
        std::fs::copy(example.join(f), dir.join("assets/sfx").join(f)).unwrap();
    }
    std::fs::copy(example.join("gem.wav"), top.path().join("outside.wav")).unwrap();
    top
}

fn post(uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn send(dir: &Path, request: Request<Body>) -> (StatusCode, serde_json::Value) {
    let state = AppState::new(Project::open(dir).unwrap(), TOKEN.into(), PORT, None);
    let response = app(state, None).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null))
}

#[tokio::test]
async fn the_project_names_its_sound_effects() {
    let top = project();
    let dir = top.path().join("game");
    let request = Request::builder()
        .uri("/api/project")
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let (status, info) = send(&dir, request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["sfx"], "assets/sfx/sfx.json");
}

#[tokio::test]
async fn a_sample_is_converted_and_played() {
    let top = project();
    let dir = top.path().join("game");
    let settings = serde_json::json!({ "file": "assets/sfx/gem.wav", "rate": 22000, "treble": 6, "gain": -6,
        "trim": true, "volume": 90 });
    let (status, a) = send(&dir, post("/api/sfx/sample", settings)).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    // the build's numbers (superdevkit sfx on the music example: 3132 bytes, 22.00 kHz, 17 frames)
    assert_eq!((a["bytes"].as_u64(), a["blocks"].as_u64(), a["frames"].as_u64()), (Some(3132), Some(348), Some(17)));
    assert_eq!(a["pitch"], 2816);
    assert_eq!(a["rate"], 22000.0);
    let played = a["played"].as_str().unwrap();
    assert!(played.len() > 1000 && played.len() % 4 == 0, "base64 of the voice's samples");
}

#[tokio::test]
async fn a_bank_is_checked_as_the_build_checks_it() {
    let top = project();
    let dir = top.path().join("game");
    let (status, a) = send(&dir, post("/api/sfx/check", serde_json::json!({ "path": "assets/sfx/sfx.json" }))).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(a["errors"], serde_json::json!([]));
    assert_eq!(a["read"], true);
    assert_eq!(a["bytes"], 3951);
    assert_eq!(a["songs"], true);
    assert_eq!(a["lines"][2], "3951 bytes of 64448 in the audio RAM (6.1 %)");
    assert_eq!(a["effects"][1]["index"], 1);
    assert_eq!(a["effects"][1]["bytes"], 819);

    // the text being edited, not the file's: its errors name the line
    let text = "{ \"sounds\": [\n { \"id\": \"gem\", \"samples\": [ { \"file\": \"gem.wav\", \"active\": true, \"rate\": 1 } ] },\n { \"id\": \"gem\", \"samples\": [] } ] }";
    let (status, a) = send(&dir, post("/api/sfx/check", serde_json::json!({ "path": "assets/sfx/sfx.json", "text": text }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(a["read"], false);
    assert_eq!(
        a["errors"],
        serde_json::json!([
            "assets/sfx/sfx.json:2: \"rate\" is a whole number from 2000 to 32000",
            "assets/sfx/sfx.json:3: two effects have the id \"gem\" (the other on line 2)"
        ])
    );
}

#[tokio::test]
async fn samples_outside_the_project_are_not_read() {
    let top = project();
    let dir = top.path().join("game");
    let (status, _) = send(
        &dir,
        post("/api/sfx/sample", serde_json::json!({ "file": "../outside.wav", "rate": 16000, "treble": 0, "gain": 0, "trim": true, "volume": 100 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let text = "{ \"sounds\": [ { \"id\": \"x\", \"samples\": [ { \"file\": \"../../../outside.wav\", \"active\": true } ] } ] }";
    let (_, a) = send(&dir, post("/api/sfx/check", serde_json::json!({ "path": "assets/sfx/sfx.json", "text": text }))).await;
    assert_eq!(a["errors"], serde_json::json!(["assets/sfx/sfx.json:1: effect \"x\": cannot read ../../../outside.wav (outside the project)"]));
}

#[tokio::test]
async fn bad_settings_and_files_are_refused() {
    let top = project();
    let dir = top.path().join("game");
    let sample = |file: &str, treble: f64| {
        post("/api/sfx/sample", serde_json::json!({ "file": file, "rate": 16000, "treble": treble, "gain": 0, "trim": true, "volume": 100 }))
    };
    assert_eq!(send(&dir, sample("assets/sfx/gem.wav", 0.25)).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(send(&dir, sample("assets/sfx/none.wav", 0.0)).await.0, StatusCode::NOT_FOUND);
    let (status, a) = send(&dir, sample("assets/sfx/sfx.json", 0.0)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(a["error"], "assets/sfx/sfx.json: not a WAV file (no RIFF/WAVE header)");
}
