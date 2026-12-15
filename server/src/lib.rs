//! superdevkit studio's server: a small web server on 127.0.0.1 that serves the studio's pages
//! (`studio/`, a React app) and a REST API on the files of one project folder, the folder with the
//! `superdevkit.toml` it was started in. It never reaches above that folder (paths.rs), and only the
//! page it opened may talk to it (guard.rs). README.md says how to run it.

pub mod api;
pub mod guard;
pub mod paths;
pub mod watch;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::{get, post};
use tokio::sync::broadcast;
use tower_http::services::{ServeDir, ServeFile};

pub use paths::Project;

/// What the handlers share.
#[derive(Clone)]
pub struct AppState {
    pub project: Arc<Project>,
    /// the secret of the address the server printed (guard.rs)
    pub token: Arc<str>,
    /// the port the server listens on, for the check of `Host`
    pub port: u16,
    /// the paths that changed on disk (watch.rs)
    pub changes: broadcast::Sender<Vec<String>>,
    /// whether `Host` and `Origin` are checked (guard.rs); off, the token alone guards the API
    pub check_host: bool,
}

impl AppState {
    pub fn new(project: Project, token: String, port: u16) -> AppState {
        AppState { project: Arc::new(project), token: token.into(), port, changes: broadcast::channel(64).0, check_host: true }
    }
}

/// The largest file the API takes (a picture, a song).
const MAX_BODY: usize = 64 * 1024 * 1024;

/// The server's routes: the API, and the studio's pages from `web` (the folder Vite builds, with
/// index.html for every other path, as an app with its own routes needs).
pub fn app(state: AppState, web: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/project", get(api::project))
        .route("/dirs", get(api::list_root))
        .route("/dirs/{*path}", get(api::list).post(api::make_dir))
        .route("/files/{*path}", get(api::read_file).put(api::write_file))
        .route("/entries/{*path}", axum::routing::delete(api::delete))
        .route("/move", post(api::rename))
        .route("/events", get(api::events))
        .fallback(|| async { (StatusCode::NOT_FOUND, axum::Json(serde_json::json!({ "error": "no such request" }))) });
    let router = Router::new().nest("/api", api);
    let router = match web {
        Some(dir) => {
            let index = dir.join("index.html");
            router.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
        }
        None => router.fallback(|| async {
            (StatusCode::NOT_FOUND, "The studio's pages are not built: npm run build in studio/ (studio/README.md).\n")
        }),
    };
    router
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(axum::middleware::from_fn_with_state(state.clone(), guard::check))
        .with_state(state)
}

/// How the studio is started.
pub struct Config {
    pub project: PathBuf,
    /// the folder with the built pages, None for the API alone
    pub web: Option<PathBuf>,
    /// 0 for any free port
    pub port: u16,
    /// ask the files every second instead of being told of changes (watch.rs)
    pub poll: bool,
    /// check `Host` and `Origin` (guard.rs); off for a browser that reaches the port through a
    /// tunnel or proxy under another address
    pub check_host: bool,
}

/// A server, bound and ready: its address with the token, and the future that serves until the process ends.
pub struct Studio {
    pub url: String,
    listener: tokio::net::TcpListener,
    router: Router,
    _watcher: Box<dyn notify::Watcher + Send>,
}

impl Studio {
    /// Opens the project and binds the port.
    pub async fn bind(config: Config) -> Result<Studio, String> {
        let project = Project::open(&config.project)?;
        let listener = tokio::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))
            .await
            .map_err(|e| format!("port {}: {e}", config.port))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = guard::new_token();
        let url = format!("http://127.0.0.1:{port}/?token={token}");
        let mut state = AppState::new(project, token, port);
        state.check_host = config.check_host;
        let watcher = watch::start(state.project.clone(), state.changes.clone(), config.poll)
            .map_err(|e| format!("watching {}: {e}", state.project.root().display()))?;
        let router = app(state, config.web);
        Ok(Studio { url, listener, router, _watcher: watcher })
    }

    /// Serves until the process ends.
    pub async fn serve(self) -> std::io::Result<()> {
        axum::serve(self.listener, self.router).await
    }
}
