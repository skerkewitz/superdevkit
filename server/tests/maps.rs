//! The Map Lab's API (maps.rs): a level file checked with the looks of its cells, a picture's pixels, with
//! the kit's converter; and what it refuses. Er-Tüp's stages are the level files.

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use superdevkit_studio::{AppState, Project, app};
use tower::ServiceExt;

const PORT: u16 = 7777;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";

/// A project with Er-Tüp's superdevkit.toml, stage 1 and its pictures, and a picture outside it.
fn project() -> tempfile::TempDir {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ertuep");
    let top = tempfile::tempdir().unwrap();
    let dir = top.path().join("game");
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::copy(example.join("superdevkit.toml"), dir.join("superdevkit.toml")).unwrap();
    for entry in std::fs::read_dir(example.join("assets")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "png") || path.ends_with("stage1.map.json") {
            std::fs::copy(&path, dir.join("assets").join(path.file_name().unwrap())).unwrap();
        }
    }
    std::fs::copy(dir.join("assets/stage_bar.png"), top.path().join("outside.png")).unwrap();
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

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::empty())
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
async fn a_level_file_has_the_look_of_every_cell() {
    let top = project();
    let dir = top.path().join("game");
    let (status, a) = send(&dir, post("/api/map/looks", serde_json::json!({ "path": "assets/stage1.map.json" }))).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(a["errors"], serde_json::json!([]));
    assert_eq!((a["read"].as_bool(), a["listed"].as_bool(), a["name"].as_str()), (Some(true), Some(true), Some("stage1")));
    assert_eq!(a["cell"], 16);
    let level = &a["levels"][0];
    let (width, height) = (level["width"].as_u64().unwrap() as usize, level["height"].as_u64().unwrap() as usize);
    let cells = level["cells"].as_array().unwrap();
    assert_eq!(cells.len(), height);
    assert!(cells.iter().all(|r| r.as_array().unwrap().len() == width));
    let looks = a["looks"].as_array().unwrap();
    let max = cells.iter().flat_map(|r| r.as_array().unwrap()).map(|n| n.as_u64().unwrap()).max().unwrap();
    assert_eq!(max as usize, looks.len() - 1, "every look is used");
    assert!(looks.iter().any(|l| l["block"].is_number() && l["sheet"].is_string()), "{looks:?}");
    let sheets = a["sheets"].as_array().unwrap();
    assert!(sheets.iter().all(|s| s["palette"] == true && s["file"].as_str().unwrap().starts_with("assets/")), "{sheets:?}");
}

#[tokio::test]
async fn the_text_of_the_page_is_checked_rather_than_the_file() {
    let top = project();
    let dir = top.path().join("game");
    let text = std::fs::read_to_string(dir.join("assets/stage1.map.json")).unwrap();
    let broken = text.replacen("\"cell\": 16", "\"cell\": 12", 1);
    let (status, a) = send(&dir, post("/api/map/looks", serde_json::json!({ "path": "assets/stage1.map.json", "text": broken }))).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(a["read"], false);
    let line = text.lines().position(|l| l.contains("\"cell\"")).unwrap() + 1;
    assert_eq!(a["errors"], serde_json::json!([format!("assets/stage1.map.json, line {line}: \"cell\" has to be a multiple of 8")]));
    assert_eq!(a["levels"], serde_json::json!([]));
}

#[tokio::test]
async fn a_mistake_after_the_rows_keeps_the_looks() {
    let top = project();
    let dir = top.path().join("game");
    let text = std::fs::read_to_string(dir.join("assets/stage1.map.json")).unwrap();
    let broken = text.replacen("\"type\": \"wave\"", "\"type\": \"bee\"", 1);
    let (_, a) = send(&dir, post("/api/map/looks", serde_json::json!({ "path": "assets/stage1.map.json", "text": broken }))).await;
    assert_eq!(a["read"], true);
    assert!(a["errors"][0].as_str().unwrap().ends_with("no type of object \"bee\""), "{a}");
    assert!(a["levels"][0]["cells"].is_array());
}

#[tokio::test]
async fn a_picture_outside_the_project_is_not_read() {
    let top = project();
    let dir = top.path().join("game");
    let text = std::fs::read_to_string(dir.join("assets/stage1.map.json")).unwrap();
    let outside = text.replacen("\"assets/stage_bar.png\"", "\"../outside.png\"", 1);
    assert_ne!(outside, text);
    let (_, a) = send(&dir, post("/api/map/looks", serde_json::json!({ "path": "assets/stage1.map.json", "text": outside }))).await;
    assert_eq!(a["read"], false);
    assert!(a["errors"][0].as_str().unwrap().ends_with("no such picture: ../outside.png"), "{a}");
    let (status, _) = send(&dir, get("/api/map/picture?path=../outside.png")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_level_file_outside_superdevkit_toml_is_named_after_its_file() {
    let top = project();
    let dir = top.path().join("game");
    std::fs::copy(dir.join("assets/stage1.map.json"), dir.join("assets/extra.map.json")).unwrap();
    let (_, a) = send(&dir, post("/api/map/looks", serde_json::json!({ "path": "assets/extra.map.json" }))).await;
    assert_eq!((a["listed"].as_bool(), a["name"].as_str()), (Some(false), Some("extra")));
}

#[tokio::test]
async fn a_picture_has_its_size_palette_and_pixels() {
    let top = project();
    let dir = top.path().join("game");
    let (status, a) = send(&dir, get("/api/map/picture?path=assets/stage_bar.png")).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    let (width, height) = (a["width"].as_u64().unwrap(), a["height"].as_u64().unwrap());
    assert!(a["palette"].as_array().unwrap().len() <= 256);
    let pixels = a["pixels"].as_str().unwrap();
    assert_eq!(pixels.len() as u64, (width * height).div_ceil(3) * 4, "base64 of a byte a pixel");
    let (status, a) = send(&dir, get("/api/map/picture?path=assets/stage1.map.json")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(a["error"], "assets/stage1.map.json: not a PNG file");
    let (status, _) = send(&dir, get("/api/map/picture?path=assets/gone.png")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_level_files_are_found_with_their_names() {
    let top = project();
    let dir = top.path().join("game");
    std::fs::create_dir_all(dir.join("levels/more")).unwrap();
    std::fs::create_dir_all(dir.join("build/gen")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    for f in ["levels/more/caves-2.map.json", "build/gen/old.map.json", ".hidden/x.map.json", "assets/notes.json"] {
        std::fs::write(dir.join(f), "{}").unwrap();
    }
    let (status, a) = send(&dir, get("/api/map/files")).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(
        a,
        serde_json::json!([
            { "path": "assets/stage1.map.json", "name": "stage1", "listed": true },
            { "path": "levels/more/caves-2.map.json", "name": "map", "listed": false },
        ])
    );
}

#[tokio::test]
async fn each_kind_has_a_look_for_the_list() {
    let top = project();
    let dir = top.path().join("game");
    let (_, a) = send(&dir, post("/api/map/looks", serde_json::json!({ "path": "assets/stage1.map.json" }))).await;
    let text = std::fs::read_to_string(dir.join("assets/stage1.map.json")).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(a["kinds"].as_array().unwrap().len(), doc["kinds"].as_array().unwrap().len());
}
