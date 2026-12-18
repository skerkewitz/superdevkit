//! The asset view's list (assets.rs): the studio's CatchMe, every asset with what it names; a project without
//! asset files.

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

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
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

/// The paths an asset names, by its path.
fn uses(a: &serde_json::Value, path: &str) -> Vec<String> {
    let asset = a["assets"].as_array().unwrap().iter().find(|x| x["path"] == path).unwrap_or_else(|| panic!("no {path} in {a}"));
    asset["uses"].as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn every_asset_with_what_it_names() {
    let top = project();
    let dir = top.path().join("game");
    let (status, a) = send(&dir, get("/api/assets")).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(a["folders"], serde_json::json!(["assets"]));
    // a kind names the level it walks on and spawns from, the kind it touches, and the file of its animations
    assert_eq!(uses(&a, "assets/cat.actor.json"), ["assets/maze.map.json", "assets/mouse.actor.json", "assets/sprites.sprite.json"]);
    assert_eq!(uses(&a, "assets/mouse.actor.json"), ["assets/maze.map.json", "assets/sprites.sprite.json"]);
    // a scene its map and the song it plays
    assert_eq!(uses(&a, "assets/play.scene.json"), ["assets/maze.map.json", "assets/music/chase.wav"]);
    assert_eq!(uses(&a, "assets/title.scene.json"), ["assets/maze.map.json"]);
    // a sprite file its layers; a level file its sheets, a sprite file among them
    assert_eq!(uses(&a, "assets/sprites.sprite.json"), ["assets/sprites.png"]);
    assert!(uses(&a, "assets/maze.map.json").contains(&"assets/sprites.sprite.json".to_string()));
    // the game file its kinds, scenes, and the pictures and sheets of its screen
    let game = uses(&a, "assets/catchme.game.json");
    for p in ["assets/cat.actor.json", "assets/cheese.actor.json", "assets/title.scene.json", "assets/maze_gfx.png", "assets/pal_scared.png", "assets/sprites.sprite.json"] {
        assert!(game.contains(&p.to_string()), "{p} in {game:?}");
    }

    let find = |path: &str| a["assets"].as_array().unwrap().iter().find(|x| x["path"] == path).cloned().unwrap();
    assert_eq!(find("assets/maze.map.json")["kind"], "level");
    assert_eq!(find("assets/maze.map.json")["name"], "maze");
    assert_eq!(find("assets/sprites.sprite.json")["picture"], "assets/sprites.png");
    assert_eq!(find("assets/sprites.sprite.json")["cell"], 16, "its first sprite shows it");
    assert_eq!(find("assets/maze_gfx.png")["cell"], serde_json::Value::Null, "a picture shows whole");
    // a picture of [graphics] has its name; a PNG that only a sprite file's layer is has its file's
    assert_eq!(find("assets/maze_gfx.png")["name"], "maze_gfx");
    assert_eq!(find("assets/sprites.png")["kind"], "picture");
    assert_eq!(find("assets/sprites.png")["name"], "sprites.png");
    assert_eq!(find("assets/music/chase.wav")["kind"], "song");
    assert_eq!(find("assets/music/chase.wav")["name"], "chase");
}

#[tokio::test]
async fn a_file_that_cannot_be_read_names_nothing() {
    let top = project();
    let dir = top.path().join("game");
    std::fs::write(dir.join("assets/cat.actor.json"), "{ \"actor\": 1, \"walk\": ").unwrap();
    let (status, a) = send(&dir, get("/api/assets")).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert!(uses(&a, "assets/cat.actor.json").is_empty());
    assert_eq!(uses(&a, "assets/mouse.actor.json"), ["assets/maze.map.json", "assets/sprites.sprite.json"]);
}

#[tokio::test]
async fn a_project_without_asset_files() {
    let top = tempfile::tempdir().unwrap();
    std::fs::write(top.path().join("superdevkit.toml"), "name = \"plain\"\nsources = [\"src\"]\n").unwrap();
    let (status, a) = send(top.path(), get("/api/assets")).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert_eq!(a, serde_json::json!({ "folders": [], "assets": [] }));
}
