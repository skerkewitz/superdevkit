//! The REST API, called in the process (no port): what it does with the project's files, and what it
//! refuses: other hosts and origins, requests without the token, paths outside the project.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use superdevkit_studio::{AppState, Project, app, watch};
use tower::ServiceExt;

const PORT: u16 = 7777;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("superdevkit.toml"), "name = \"demo\"\nsources = [\"src\"]\n").unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    std::fs::write(dir.path().join(".git/config"), "[core]\n").unwrap();
    dir
}

fn state(dir: &Path) -> AppState {
    AppState::new(Project::open(dir).unwrap(), TOKEN.into(), PORT, None)
}

/// A request as the studio's page sends it.
fn request(method: &str, uri: &str, body: impl Into<Body>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, format!("127.0.0.1:{PORT}"))
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(body.into())
        .unwrap()
}

async fn send(dir: &Path, request: Request<Body>) -> (StatusCode, String) {
    let response = app(state(dir), None).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn the_project_has_its_name() {
    let dir = project();
    let (status, body) = send(dir.path(), request("GET", "/api/project", Body::empty())).await;
    assert_eq!(status, StatusCode::OK);
    let info: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(info["name"], "demo");
}

#[tokio::test]
async fn folders_list_their_entries_without_git() {
    let dir = project();
    let (status, body) = send(dir.path(), request("GET", "/api/dirs", Body::empty())).await;
    assert_eq!(status, StatusCode::OK);
    let entries: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["src", "superdevkit.toml"], "folders first, .git left out");
    assert_eq!(entries[0]["dir"], true);

    let (status, body) = send(dir.path(), request("GET", "/api/dirs/src", Body::empty())).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("\"main.c\"") && body.contains("\"size\":29"), "{body}");
}

#[tokio::test]
async fn files_are_read_written_and_made() {
    let dir = project();
    let (status, body) = send(dir.path(), request("GET", "/api/files/src/main.c", Body::empty())).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "int main(void) { return 0; }\n"));

    let (status, _) = send(dir.path(), request("PUT", "/api/files/src/main.c", "int main(void) { return 1; }\n")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(std::fs::read_to_string(dir.path().join("src/main.c")).unwrap(), "int main(void) { return 1; }\n");

    let (status, _) = send(dir.path(), request("PUT", "/api/files/src/new.h", "#pragma once\n")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(dir.path().join("src/new.h").is_file());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("src")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(leftovers.len(), 2, "no temporary file stays: {leftovers:?}");

    let (status, _) = send(dir.path(), request("PUT", "/api/files/none/new.h", "")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the folder must exist");
    let (status, _) = send(dir.path(), request("PUT", "/api/files/src", "")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a folder is not written as a file");
}

#[tokio::test]
async fn folders_are_made_moved_and_removed() {
    let dir = project();
    let (status, _) = send(dir.path(), request("POST", "/api/dirs/assets", Body::empty())).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = send(dir.path(), request("POST", "/api/dirs/assets", Body::empty())).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let moved = r#"{"from": "src/main.c", "to": "assets/main.c"}"#;
    let mut req = request("POST", "/api/move", moved);
    req.headers_mut().insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    let (status, _) = send(dir.path(), req).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(dir.path().join("assets/main.c").is_file() && !dir.path().join("src/main.c").exists());

    let into_itself = r#"{"from": "assets", "to": "assets/inner"}"#;
    let mut req = request("POST", "/api/move", into_itself);
    req.headers_mut().insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    let (status, _) = send(dir.path(), req).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = send(dir.path(), request("DELETE", "/api/entries/assets", Body::empty())).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!dir.path().join("assets").exists());
}

#[tokio::test]
async fn nothing_outside_the_project_is_reached() {
    let dir = project();
    for uri in [
        "/api/files/../outside",
        "/api/files/src/../../outside",
        "/api/files/%2e%2e/outside",
        "/api/files/src%2f..%2f..%2foutside",
        "/api/files//etc/passwd",
        "/api/dirs/..",
    ] {
        let (status, body) = send(dir.path(), request("GET", uri, Body::empty())).await;
        assert!(status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND, "{uri}: {status} {body}");
    }
    for (method, uri) in [("GET", "/api/files/.git/config"), ("PUT", "/api/files/.git/config"), ("GET", "/api/dirs/.git")] {
        let (status, _) = send(dir.path(), request(method, uri, Body::empty())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    let (status, _) = send(dir.path(), request("DELETE", "/api/entries/src/..", Body::empty())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(dir.path().join("src/main.c").is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_out_of_the_project_is_refused() {
    let dir = project();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("out")).unwrap();
    let (status, _) = send(dir.path(), request("GET", "/api/files/out/secret", Body::empty())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(dir.path(), request("PUT", "/api/files/out/new", "x")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!outside.path().join("new").exists());
}

#[tokio::test]
async fn the_api_wants_the_token() {
    let dir = project();
    let mut req = request("GET", "/api/project", Body::empty());
    req.headers_mut().remove(header::AUTHORIZATION);
    assert_eq!(send(dir.path(), req).await.0, StatusCode::UNAUTHORIZED);

    let mut req = request("GET", "/api/project", Body::empty());
    req.headers_mut().insert(header::AUTHORIZATION, "Bearer 0123456789abcdef0123456789abcdee".parse().unwrap());
    assert_eq!(send(dir.path(), req).await.0, StatusCode::UNAUTHORIZED);

    // EventSource cannot set headers: the token may come in the query
    let mut req = request("GET", &format!("/api/project?token={TOKEN}"), Body::empty());
    req.headers_mut().remove(header::AUTHORIZATION);
    assert_eq!(send(dir.path(), req).await.0, StatusCode::OK);
}

#[tokio::test]
async fn other_hosts_and_origins_are_refused() {
    let dir = project();
    let mut req = request("GET", "/api/project", Body::empty());
    req.headers_mut().insert(header::HOST, "evil.example:7777".parse().unwrap());
    assert_eq!(send(dir.path(), req).await.0, StatusCode::FORBIDDEN, "DNS rebinding");

    let mut req = request("PUT", "/api/files/src/main.c", "x");
    req.headers_mut().insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(dir.path(), req).await.0, StatusCode::FORBIDDEN, "another site's page");
    assert!(std::fs::read_to_string(dir.path().join("src/main.c")).unwrap().starts_with("int main"));

    let mut req = request("GET", "/api/project", Body::empty());
    req.headers_mut().insert(header::ORIGIN, format!("http://localhost:{PORT}").parse().unwrap());
    assert_eq!(send(dir.path(), req).await.0, StatusCode::OK, "the studio's own page");
}

#[tokio::test]
async fn the_pages_need_no_token_but_the_right_host() {
    let dir = project();
    let web = tempfile::tempdir().unwrap();
    std::fs::write(web.path().join("index.html"), "<!DOCTYPE html><title>studio</title>").unwrap();
    let get = |uri: &str| Request::builder().uri(uri).header(header::HOST, format!("localhost:{PORT}")).body(Body::empty()).unwrap();
    for uri in ["/", "/some/route/of/the/app"] {
        let response = app(state(dir.path()), Some(web.path().to_path_buf())).oneshot(get(uri)).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
    }
    let mut req = get("/");
    req.headers_mut().insert(header::HOST, "evil.example".parse().unwrap());
    let response = app(state(dir.path()), Some(web.path().to_path_buf())).oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn changes_on_disk_are_reported() {
    let dir = project();
    let state = state(dir.path());
    let mut events = state.events.subscribe();
    let _watcher = watch::start(Arc::clone(&state.project), state.events.clone(), false).unwrap();
    std::fs::write(dir.path().join("src/main.c"), "int main(void) { return 2; }\n").unwrap();
    std::fs::write(dir.path().join(".git/config"), "[core]\n# changed\n").unwrap();
    let event = tokio::time::timeout(Duration::from_secs(5), events.recv()).await.expect("an event").unwrap();
    assert_eq!(event.name, "change");
    let paths: Vec<String> = serde_json::from_str(&event.data).unwrap();
    assert!(paths.contains(&"src/main.c".to_string()), "{paths:?}");
    assert!(paths.iter().all(|p| !p.starts_with(".git")), "{paths:?}");
}

#[tokio::test]
async fn reading_a_file_is_no_change() {
    // (an open tab reads its file again on every change: reading must not count as one, or the two go on forever)
    let dir = project();
    let state = state(dir.path());
    let mut events = state.events.subscribe();
    let _watcher = watch::start(Arc::clone(&state.project), state.events.clone(), false).unwrap();
    let (status, _) = send(dir.path(), request("GET", "/api/files/src/main.c", Body::empty())).await;
    assert_eq!(status, StatusCode::OK);
    let _ = std::fs::read(dir.path().join("src/main.c")).unwrap();
    let event = tokio::time::timeout(Duration::from_millis(600), events.recv()).await;
    assert!(event.is_err(), "reading made an event: {:?}", event.map(|e| e.map(|e| e.data)));
}

#[tokio::test]
async fn without_the_host_check_the_token_alone_guards() {
    let dir = project();
    let mut state = state(dir.path());
    state.check_host = false;
    let tunneled = |token: Option<&str>| {
        let mut builder = Request::builder()
            .method("PUT")
            .uri("/api/files/src/main.c")
            .header(header::HOST, "127.0.0.1:54321")
            .header(header::ORIGIN, "http://127.0.0.1:54321");
        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        builder.body(Body::from("int x;\n")).unwrap()
    };
    let response = app(state.clone(), None).oneshot(tunneled(Some(TOKEN))).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT, "another Host and Origin, with the token");
    let response = app(state, None).oneshot(tunneled(None)).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "still not without it");
}

#[tokio::test]
async fn the_web_build_is_served_under_game() {
    let dir = project();
    let get = |uri: &str| Request::builder().uri(uri).header(header::HOST, format!("127.0.0.1:{PORT}")).body(Body::empty()).unwrap();
    let response = app(state(dir.path()), None).oneshot(get("/game/")).await.unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR, "no web build yet");

    std::fs::create_dir_all(dir.path().join("build/web")).unwrap();
    std::fs::write(dir.path().join("build/web/index.html"), "<!DOCTYPE html><title>game</title>").unwrap();
    std::fs::write(dir.path().join("build/web/index.wasm"), b"\0asm").unwrap();
    let response = app(state(dir.path()), None).oneshot(get("/game/")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK, "no token needed: the page loads its own files");
    let response = app(state(dir.path()), None).oneshot(get("/game/index.wasm")).await.unwrap();
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/wasm");
    let response = app(state(dir.path()), None).oneshot(get("/game/../../superdevkit.toml")).await.unwrap();
    assert_ne!(response.status(), StatusCode::OK);
}
