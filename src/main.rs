//! Updates one git checkout when GitHub sends a signed push event.
use std::{env, process::Stdio, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use tokio::{net::TcpListener, process::Command, sync::Mutex, time::timeout};

struct Site {
    secret: String,
    dir: String,
    /// Two pulls at the same time stop each other on the git lock file.
    pull: Mutex<()>,
}

fn signed(secret: &str, header: Option<&str>, body: &[u8]) -> bool {
    let Some(hex) = header.and_then(|h| h.strip_prefix("sha256=")) else {
        return false;
    };
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let sent: Vec<u8> = (0..64)
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect();
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    mac.update(body);
    mac.verify_slice(&sent).is_ok()
}

/// The event content selects nothing: the folder and the branch are fixed, so a repeated event is harmless.
async fn update(
    State(site): State<Arc<Site>>,
    headers: HeaderMap,
    body: Bytes,
) -> (StatusCode, &'static str) {
    let header = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok());
    if !signed(&site.secret, header, &body) {
        return (StatusCode::FORBIDDEN, "Invalid signature");
    }
    let _one = site.pull.lock().await;
    let run = Command::new("git")
        .args(["-C", &site.dir, "pull", "--ff-only", "origin", "main"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    match timeout(Duration::from_secs(25), run).await {
        Ok(Ok(out)) if out.status.success() => {
            println!("updated: {}", String::from_utf8_lossy(&out.stdout).trim());
            (StatusCode::OK, "Updated")
        }
        Ok(Ok(out)) => {
            eprintln!(
                "git pull failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "Update failed")
        }
        Ok(Err(e)) => {
            eprintln!("cannot start git: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Update failed")
        }
        Err(_) => {
            eprintln!("git pull took more than 25 seconds");
            (StatusCode::INTERNAL_SERVER_ERROR, "Update failed")
        }
    }
}

fn app(site: Site, path: &str) -> Router {
    Router::new()
        .route(path, post(update))
        .route("/health", get(|| async { "ok" }))
        .with_state(Arc::new(site))
}

fn setting(name: &str) -> String {
    env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| panic!("{name} is not set"))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let site = Site {
        secret: setting("WEBHOOK_SECRET"),
        dir: setting("SITE_DIR"),
        pull: Mutex::new(()),
    };
    let listener = TcpListener::bind(setting("LISTEN")).await?;
    axum::serve(listener, app(site, &setting("WEBHOOK_PATH"))).await
}

#[cfg(test)]
mod tests {
    use super::signed;

    // Example from the GitHub documentation "Validating webhook deliveries".
    const SECRET: &str = "It's a Secret to Everybody";
    const GOOD: &str = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";

    #[test]
    fn accepts_only_the_correct_signature() {
        assert!(signed(SECRET, Some(GOOD), b"Hello, World!"));
        assert!(!signed(SECRET, Some(GOOD), b"Hello, World?"));
        assert!(!signed("other", Some(GOOD), b"Hello, World!"));
        assert!(!signed(SECRET, None, b"Hello, World!"));
        for bad in [
            "",
            "sha256=",
            "sha1=757107ea",
            &GOOD[..70],
            &GOOD[7..],
            &format!("sha256={}", "é".repeat(32)),
        ] {
            assert!(!signed(SECRET, Some(bad), b"Hello, World!"), "{bad}");
        }
    }
}
