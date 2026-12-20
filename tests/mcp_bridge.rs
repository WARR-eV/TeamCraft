//! The `teamcraft mcp` stdio bridge against stand-in servers on loopback
//! (threat model F17): it follows no redirect, so the token never goes
//! along to another address, and it refuses `http://` to another machine
//! unless `--allow-http` is given. No database needed.

use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use tokio::io::AsyncWriteExt;

const PING: &str = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n";

/// Not a real token: the bridge only checks that it is one word.
const TOKEN: &str = "bridge-test-token";

/// Serves `router` on a free loopback port; returns `http://127.0.0.1:<port>`.
async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

struct Run {
    success: bool,
    stdout: String,
    stderr: String,
}

/// Runs `teamcraft mcp <args>` with `stdin`, until it ends (stdin closed).
async fn bridge(args: &[&str], stdin: &str) -> Run {
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_teamcraft"))
        .arg("mcp")
        .args(args)
        .env("TEAMCRAFT_TOKEN", TOKEN)
        .env_remove("TEAMCRAFT_SERVER")
        .env("NO_PROXY", "*")
        .env_remove("HTTP_PROXY")
        .env_remove("http_proxy")
        .env_remove("ALL_PROXY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    // A refused start may close stdin before everything is written.
    let _ = input.write_all(stdin.as_bytes()).await;
    drop(input);
    let out = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .expect("the bridge did not end")
        .unwrap();
    Run {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// A stand-in MCP endpoint that counts the requests that reach it and
/// whether they carried the token.
async fn endpoint() -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let with_token = Arc::new(AtomicUsize::new(0));
    let (h, t) = (hits.clone(), with_token.clone());
    let router = Router::new().route(
        "/api/v1/mcp",
        post(move |headers: HeaderMap| {
            let (h, t) = (h.clone(), t.clone());
            async move {
                h.fetch_add(1, Ordering::SeqCst);
                if headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    == Some(&format!("Bearer {TOKEN}"))
                {
                    t.fetch_add(1, Ordering::SeqCst);
                }
                Json(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "result": {} }))
            }
        }),
    );
    (serve(router).await, hits, with_token)
}

#[tokio::test]
async fn the_bridge_follows_no_redirect() {
    let (target, hits, with_token) = endpoint().await;

    // The stand-in answers the bridge directly: the setup works.
    let run = bridge(&["--server", &target], PING).await;
    assert!(run.success, "{}", run.stderr);
    assert!(run.stdout.contains("\"result\""), "{}", run.stdout);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert_eq!(with_token.load(Ordering::SeqCst), 1);

    // A server that redirects every request to the stand-in.
    let location = format!("{target}/api/v1/mcp");
    let redirecting = serve(Router::new().route(
        "/api/v1/mcp",
        post(move || {
            let location = location.clone();
            async move {
                (
                    StatusCode::TEMPORARY_REDIRECT,
                    [(header::LOCATION, location)],
                )
                    .into_response()
            }
        }),
    ))
    .await;
    let run = bridge(&["--server", &redirecting], PING).await;
    assert!(run.success, "{}", run.stderr);
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "the redirect was followed: {}",
        run.stderr
    );
    let answer: serde_json::Value = serde_json::from_str(run.stdout.trim()).unwrap();
    assert_eq!(answer["id"], 1);
    let message = answer["error"]["message"].as_str().unwrap();
    assert!(message.contains("does not follow redirects"), "{message}");
    assert!(run.stderr.contains("redirect"), "{}", run.stderr);
    assert!(!run.stderr.contains(TOKEN) && !run.stdout.contains(TOKEN));
}

#[tokio::test]
async fn cleartext_to_another_machine_needs_allow_http() {
    let run = bridge(&["--server", "http://pdm.invalid:8080"], PING).await;
    assert!(!run.success, "{}", run.stdout);
    assert!(run.stderr.contains("--allow-http"), "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);

    // With the flag it starts and warns; the address does not exist, so the
    // request fails as a JSON-RPC error.
    let run = bridge(
        &["--server", "http://pdm.invalid:8080", "--allow-http"],
        PING,
    )
    .await;
    assert!(run.success, "{}", run.stderr);
    assert!(run.stderr.contains("warning"), "{}", run.stderr);
    let answer: serde_json::Value = serde_json::from_str(run.stdout.trim()).unwrap();
    assert_eq!(answer["id"], 1);
    assert!(answer["error"]["message"].is_string());

    // https:// needs no flag (refused only later, by the missing server).
    let run = bridge(&["--server", "https://pdm.invalid"], PING).await;
    assert!(run.success, "{}", run.stderr);
    assert!(!run.stderr.contains("warning"), "{}", run.stderr);
}
