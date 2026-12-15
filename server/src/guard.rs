//! Who may talk to the server. It listens on 127.0.0.1 only, but every web page open in the same
//! browser can send requests there, so three checks come before anything else:
//!
//! - `Host` must be this server's (`127.0.0.1:<port>` or `localhost:<port>`), against DNS rebinding:
//!   a page of another site whose name was made to point to 127.0.0.1 sends its own name.
//! - `Origin`, when the browser sends one, must be this server's: another site's page may not write.
//! - Every request to `/api/` carries the token from the address the server printed, as
//!   `Authorization: Bearer <token>` or, for EventSource, which cannot set headers, `?token=<token>`.
//!
//! `--no-host-check` leaves the first two out, for a browser that reaches the port through a tunnel or a
//! proxy under another address (the browser of Orca's desktop app); the token alone guards the API then.

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::AppState;

/// A new token: 128 random bits as 32 hexadecimal digits.
pub fn new_token() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system's random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The middleware that applies the checks above.
pub async fn check(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if let Err(why) = allowed(&state, &request) {
        let status = if why == WRONG_TOKEN { StatusCode::UNAUTHORIZED } else { StatusCode::FORBIDDEN };
        return (status, axum::Json(serde_json::json!({ "error": why }))).into_response();
    }
    next.run(request).await
}

const WRONG_TOKEN: &str = "no or wrong token: open the address the studio printed";

fn allowed(state: &AppState, request: &Request) -> Result<(), &'static str> {
    let hosts = [format!("127.0.0.1:{}", state.port), format!("localhost:{}", state.port)];
    let host = request.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if state.check_host && !hosts.iter().any(|h| h == host) {
        eprintln!("superdevkit-studio: refused a request for Host {host:?} (this server is {}; --no-host-check allows any)", hosts[0]);
        return Err("not this server's Host");
    }
    if let Some(origin) = request.headers().get(header::ORIGIN).filter(|_| state.check_host) {
        let origin = origin.to_str().unwrap_or("");
        if !hosts.iter().any(|h| origin == format!("http://{h}")) {
            eprintln!("superdevkit-studio: refused a request from Origin {origin:?} (--no-host-check allows any)");
            return Err("a page of another origin");
        }
    }
    if request.uri().path().starts_with("/api/") && !has_token(state, request) {
        return Err(WRONG_TOKEN);
    }
    Ok(())
}

fn has_token(state: &AppState, request: &Request) -> bool {
    let bearer = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "));
    let query = request
        .uri()
        .query()
        .and_then(|q| q.split('&').find_map(|pair| pair.strip_prefix("token=")));
    [bearer, query].into_iter().flatten().any(|given| same(given.as_bytes(), state.token.as_bytes()))
}

/// Equal, in a time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_and_new() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }

    #[test]
    fn same_compares_bytes() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
    }
}
