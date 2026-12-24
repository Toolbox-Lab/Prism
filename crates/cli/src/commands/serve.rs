//! `grat serve` - local HTTP + WebSocket server for trace streaming.
//!
//! Endpoints:
//! - `GET /health` - liveness and service metadata.
//! - `GET /v1/traces` - recently received trace updates.
//! - `POST /v1/traces` - submit a trace update; it is broadcast to every
//!   connected WebSocket client.
//! - `GET /ws` - WebSocket stream of trace updates as JSON text frames.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

/// How many recent trace updates are kept for late-joining clients.
const RECENT_TRACE_LIMIT: usize = 100;
/// Broadcast channel capacity.
const BROADCAST_CAPACITY: usize = 256;

#[derive(clap::Args, Debug)]
pub struct ServeArgs {
    /// Port to listen on
    #[arg(long, default_value_t = 8080)]
    pub port: u16,
    /// Address to bind
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
    /// Stellar network to report (e.g. mainnet, testnet or an RPC URL)
    #[arg(long, default_value = "testnet")]
    pub network: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TraceUpdate {
    /// Identifier: receive timestamp plus a sequence number.
    pub id: String,
    /// Seconds since the Unix epoch when the update was received.
    pub received_at_unix: u64,
    /// The trace payload as submitted by the client.
    pub payload: serde_json::Value,
}

/// Shared server state.
#[derive(Clone)]
pub struct AppState {
    network: Arc<str>,
    sender: broadcast::Sender<TraceUpdate>,
    recent: Arc<Mutex<VecDeque<TraceUpdate>>>,
    sequence: Arc<AtomicU64>,
}

impl AppState {
    pub fn new(network: &str) -> Self {
        let (sender, _) = broadcast::channel(BROADCAST_CAPACITY);
        Self {
            network: Arc::from(network),
            sender,
            recent: Arc::new(Mutex::new(VecDeque::new())),
            sequence: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Store and broadcast a trace update.
    pub fn record(&self, payload: serde_json::Value) -> TraceUpdate {
        let received_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        let update = TraceUpdate {
            id: format!("{received_at_unix}-{sequence}"),
            received_at_unix,
            payload,
        };

        if let Ok(mut recent) = self.recent.lock() {
            if recent.len() == RECENT_TRACE_LIMIT {
                recent.pop_back();
            }
            recent.push_front(update.clone());
        }

        // Err only means "no subscribers"; the update is still kept above.
        let _ = self.sender.send(update.clone());
        update
    }

    pub fn recent(&self) -> Vec<TraceUpdate> {
        self.recent
            .lock()
            .map(|recent| recent.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn recent_len(&self) -> usize {
        self.recent.lock().map_or(0, |recent| recent.len())
    }
}

/// Build the application router for `state`.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/traces", get(list_traces).post(submit_trace))
        .route("/ws", get(websocket_handler))
        .with_state(state)
}

async fn health(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "service": "grat-serve",
        "version": grat_core::VERSION,
        "network": state.network.as_ref(),
        "recent_traces": state.recent_len(),
    }))
}

async fn list_traces(State(state): State<AppState>) -> Json<Vec<TraceUpdate>> {
    Json(state.recent())
}

async fn submit_trace(
    State(state): State<AppState>,
    Json(payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    let update = state.record(payload);
    (StatusCode::ACCEPTED, Json(update))
}

async fn websocket_handler(
    websocket: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    websocket.on_upgrade(move |socket| stream_traces(socket, state))
}

async fn stream_traces(mut socket: WebSocket, state: AppState) {
    let mut receiver = state.sender.subscribe();

    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            update = receiver.recv() => match update {
                Ok(update) => {
                    let Ok(text) = serde_json::to_string(&update) else { continue };
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}

pub async fn run(args: ServeArgs) -> anyhow::Result<()> {
    let state = AppState::new(&args.network);
    let app = router(state);
    let listener = tokio::net::TcpListener::bind((args.host.as_str(), args.port)).await?;

    println!(
        "grat serve listening on http://{}:{} (network: {}, ws: /ws)",
        args.host, args.port, args.network
    );

    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    async fn body_string(response: axum::response::Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[tokio::test]
    async fn health_reports_ok_and_the_network() {
        let app = router(AppState::new("testnet"));

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = body_string(response).await;
        assert!(body.contains("\"status\":\"ok\""));
        assert!(body.contains("testnet"));
        assert!(body.contains(grat_core::VERSION));
    }

    #[tokio::test]
    async fn submitted_traces_are_listed_most_recent_first() {
        let app = router(AppState::new("testnet"));

        for payload in [r#"{"tx":"first"}"#, r#"{"tx":"second"}"#] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/v1/traces")
                        .header("content-type", "application/json")
                        .body(Body::from(payload))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::ACCEPTED);
        }

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/traces")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = body_string(response).await;
        let listed: Vec<TraceUpdate> = serde_json::from_str(&body).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].payload["tx"], "second");
        assert_eq!(listed[1].payload["tx"], "first");
    }

    #[test]
    fn bounded_recent_buffer_drops_the_oldest_updates() {
        let state = AppState::new("testnet");
        for index in 0..(RECENT_TRACE_LIMIT + 5) {
            state.record(serde_json::json!({ "index": index }));
        }

        let recent = state.recent();
        assert_eq!(recent.len(), RECENT_TRACE_LIMIT);
        assert_eq!(
            recent[0].payload["index"],
            serde_json::json!(RECENT_TRACE_LIMIT + 4)
        );
    }
}
