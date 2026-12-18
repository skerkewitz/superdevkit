//! The API of the asset files' pages (game.rs): the studio's CatchMe checked as the build checks it, with an unsaved text in
//! place of a file, and the menus; a project without asset files.

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use superdevkit_studio::{AppState, Project, app};
use tower::ServiceExt;

const PORT: u16 = 7777;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";

/// A copy of the studio's CatchMe (its assets, without the music's files), whose kit is this repository.
fn project() -> tempfile::TempDir {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let example = repo.join("examples/studio/catchme");
    let top = tempfile::tempdir().unwrap();
    let dir = top.path().join("game");
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let toml = std::fs::read_to_string(example.join("superdevkit.toml")).unwrap();
    let kit = format!("kit = {:?}", repo.to_string_lossy());
    std::fs::write(dir.join("superdevkit.toml"), toml.replacen("kit = \"../../..\"", &kit, 1)).unwrap();
    for entry in std::fs::read_dir(example.join("assets")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            std::fs::copy(&path, dir.join("assets").join(path.file_name().unwrap())).unwrap();
        }
    }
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
async fn the_asset_files_are_checked_with_the_menus() {
    let top = project();
    let dir = top.path().join("game");
    let (status, a) = send(&dir, post("/api/game/check", serde_json::json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(a["error"], serde_json::Value::Null, "{a}");
    let files: Vec<&str> = a["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert!(files.contains(&"assets/cat.actor.json") && files.contains(&"assets/play.scene.json"), "{files:?}");
    let m = &a["menus"];
    let towards = m["entries"].as_array().unwrap().iter().find(|e| e["name"] == "towards").expect("the kit's library is read");
    assert_eq!(towards["kind"], "value");
    assert_eq!(towards["asks"], serde_json::json!(["tx", "ty"]));
    assert_eq!(m["maps"][0]["name"], "maze");
    assert!(m["maps"][0]["cells"].as_array().unwrap().iter().any(|c| c == "wall"));
    assert_eq!(m["songs"], serde_json::json!(["chase"]));
    assert!(m["graphics"].as_array().unwrap().iter().any(|g| g == "maze_gfx"), "{}", m["graphics"]);

    // an unsaved text stands for its file
    let cheese = std::fs::read_to_string(dir.join("assets/cheese.actor.json")).unwrap();
    let broken = cheese.replacen("{ \"set\": \"left\", \"to\": 0 }", "{ \"go\": \"melting\" }", 1);
    let (_, a) = send(&dir, post("/api/game/check", serde_json::json!({ "texts": { "assets/cheese.actor.json": broken } }))).await;
    let error = a["error"].as_str().unwrap();
    assert!(error.starts_with("assets/cheese.actor.json:8: "), "{error}");
    assert_eq!(std::fs::read_to_string(dir.join("assets/cheese.actor.json")).unwrap(), cheese, "the file stays as it was");
}

#[tokio::test]
async fn a_project_without_asset_files() {
    let top = tempfile::tempdir().unwrap();
    std::fs::write(top.path().join("superdevkit.toml"), "name = \"plain\"\nsources = [\"src\"]\n").unwrap();
    let (status, a) = send(top.path(), post("/api/game/check", serde_json::json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(a["files"], serde_json::json!([]));
    assert_eq!(a["error"], "superdevkit.toml: no [assets] folders, where the asset files are");
    assert!(a["menus"]["buttons"].as_array().unwrap().iter().any(|b| b == "start"));
}
