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
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::get,
    Router,
};
use clap::Args;
use futures_util::{SinkExt, StreamExt as _};
use grat_core::types::config::NetworkConfig;
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

#[derive(Args)]
pub struct ServeArgs {
    #[arg(long, short, default_value = "8080")]
    pub port: u16,

    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TraceStreamMessage {
    TraceStarted {
        tx_hash: String,
        ledger_sequence: u32,
    },
    TraceNode {
        node: serde_json::Value,
        path: Vec<usize>,
    },
    ResourceUpdate {
        trace_id: String,
        cpu_used: u64,
        memory_used: u64,
        cpu_limit: u64,
        memory_limit: u64,
        read_bytes: u64,
        read_limit: u64,
        write_bytes: u64,
        write_limit: u64,
    },
    StateDiffEntry {
        key: String,
        before: Option<String>,
        after: Option<String>,
        change_type: String,
    },
    TraceCompleted {
        total_nodes: usize,
        duration_ms: u64,
    },
    TraceError {
        error: String,
    },
    DiagnosticEvents {
        events: Vec<DiagnosticEventMessage>,
    },
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DiagnosticEventMessage {
    pub event_type: String,
    pub topics: Vec<String>,
    pub data: std::collections::HashMap<String, String>,
    pub timeline_position: usize,
}

pub async fn run(args: ServeArgs, network: &NetworkConfig) -> anyhow::Result<()> {
    let network = Arc::new(network.clone());
    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;

    let api_router = Router::new()
        .route("/trace/:tx_hash", get(get_trace_api))
        .with_state(Arc::clone(&network));

    let static_dir = get_static_assets_path();
    let base_router = Router::new()
        .nest("/api", api_router)
        .route("/ws", get(ws_handler))
        .layer(TraceLayer::new_for_http());
    let app = if static_dir.exists() {
        tracing::info!("Serving web app from {}", static_dir.display());
        base_router
            .fallback_service(ServeDir::new(static_dir))
            .with_state(Arc::clone(&network))
    } else {
        tracing::warn!(
            "Web app assets not found at {}. Serving placeholder.",
            static_dir.display()
        );
        base_router
            .route("/", get(index_handler))
            .fallback(get(assets_not_found))
            .with_state(Arc::clone(&network))
    };

    println!("🚀 Grat instrumentation server starting...");
    println!("   URL: http://{addr}");
    println!("   WebSocket: ws://{addr}/ws");
    println!("   API Bridge: http://{addr}/api/trace/<tx_hash>");
    println!("   Press Ctrl+C to stop");

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

async fn assets_not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        "Web app assets are not installed. Run the web build to serve the dashboard.",
    )
}

async fn index_handler() -> Html<&'static str> {
    Html(
        r#"
        <!DOCTYPE html>
        <html>
        <head>
            <title>Grat | instrumentation</title>
            <style>
                body { background: #0f172a; color: #f8fafc; font-family: system-ui; display: flex; align-items: center; justify-content: center; height: 100vh; margin: 0; }
                .card { background: #1e293b; padding: 2rem; border-radius: 1rem; border: 1px solid #334155; text-align: center; }
                h1 { color: #38bdf8; margin: 0 0 1rem; }
            </style>
        </head>
        <body>
            <div class="card">
                <h1>Grat Instrumentation</h1>
                <p>The web dashboard is being served. Connect your front-end to <code>/ws</code> or use the <code>/api</code> endpoints.</p>
            </div>
        </body>
        </html>
    "#,
    )
}

async fn get_trace_api(
    Path(tx_hash): Path<String>,
    State(network): State<Arc<NetworkConfig>>,
) -> impl IntoResponse {
    match grat_core::replay::replay_transaction(&tx_hash, &network).await {
        Ok(trace) => axum::Json(trace).into_response(),
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("Trace failed: {e}"),
        )
            .into_response(),
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(network): State<Arc<NetworkConfig>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_connection(socket, network))
}

async fn handle_ws_connection(socket: WebSocket, network: Arc<NetworkConfig>) {
    let (mut sender, mut receiver) = socket.split();

    while let Some(Ok(msg)) = receiver.next().await {
        if let Message::Text(text) = msg {
            if let Ok(request) = serde_json::from_str::<TraceRequest>(&text) {
                let (tx, mut rx) = tokio::sync::broadcast::channel::<TraceStreamMessage>(100);
                let tx_hash = request.tx_hash.clone();
                let resume_from = request.resume_from;
                let network = Arc::clone(&network);

                tokio::spawn(async move {
                    let _ = stream_trace_replay(&tx_hash, &network, tx, resume_from).await;
                });

                loop {
                    match rx.recv().await {
                        Ok(update) => {
                            let json = serde_json::to_string(&update).unwrap();
                            if sender.send(Message::Text(json)).await.is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                            let error = TraceStreamMessage::TraceError {
                                error: format!(
                                    "Trace stream lagged by {skipped} messages; trace is incomplete"
                                ),
                            };
                            if let Ok(json) = serde_json::to_string(&error) {
                                let _ = sender.send(Message::Text(json)).await;
                            }
                            break;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    }
}

fn get_static_assets_path() -> std::path::PathBuf {
    let dirs = directories::ProjectDirs::from("com", "toolbox-lab", "grat").unwrap();
    dirs.data_dir().join("web")
}

#[derive(Debug, serde::Deserialize)]
struct TraceRequest {
    tx_hash: String,
    /// Synchronization cursor: the index of the last trace node the client has
    /// already received. When present, the server fast-forwards the replay and
    /// only streams nodes that occurred after this index (used for resuming a
    /// trace across a dropped/reconnected WebSocket instead of replaying from 0).
    #[serde(default)]
    resume_from: Option<usize>,
}

async fn stream_trace_replay(
    tx_hash: &str,
    network: &NetworkConfig,
    sender: tokio::sync::broadcast::Sender<TraceStreamMessage>,
    resume_from: Option<usize>,
) -> anyhow::Result<()> {
    let _ = sender.send(TraceStreamMessage::TraceStarted {
        tx_hash: tx_hash.to_string(),
        ledger_sequence: 0,
    });

    let ledger_state = match grat_core::replay::state::reconstruct_state(tx_hash, network).await {
        Ok(state) => state,
        Err(e) => {
            let _ = sender.send(TraceStreamMessage::TraceError {
                error: format!("Failed to reconstruct state: {e}"),
            });
            return Err(e.into());
        }
    };

    let _ = sender.send(TraceStreamMessage::TraceStarted {
        tx_hash: tx_hash.to_string(),
        ledger_sequence: ledger_state.ledger_sequence,
    });

    let trace_id = grat_core::types::trace::TraceId::new();
    let start = std::time::Instant::now();
    let result =
        match grat_core::replay::sandbox::execute_with_tracing(&ledger_state, tx_hash, trace_id)
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let _ = sender.send(TraceStreamMessage::TraceError {
                    error: format!("Sandbox execution failed: {e}"),
                });
                return Err(e.into());
            }
        };

    let state_diff = grat_core::replay::differ::compute_diff(&ledger_state, &result)?;
    let profile = grat_core::replay::profiler::generate_profile(
        &result,
        &state_diff,
        ledger_state.invocation.limits.clone(),
    )?;

    let mut node_count = 0usize;
    for (idx, event) in result.events.iter().enumerate() {
        node_count += 1;
        // Fast-forward: when the client resumes after a disconnect it tells us the
        // last node index it already received. Skip re-broadcasting those nodes so
        // the resumed stream contains only unseen trace data (no duplication, no
        // wasted bandwidth).
        if let Some(cursor) = resume_from {
            if idx <= cursor {
                continue;
            }
        }

        let node_json = serde_json::to_value(event)?;

        let _ = sender.send(TraceStreamMessage::TraceNode {
            node: node_json,
            path: vec![idx],
        });

        if idx % 10 == 0 {
            let _ = sender.send(TraceStreamMessage::ResourceUpdate {
                trace_id: result.trace_id.0.clone(),
                cpu_used: profile.total_cpu,
                memory_used: profile.total_memory,
                cpu_limit: profile.cpu_limit,
                memory_limit: profile.memory_limit,
                read_bytes: profile.total_read_bytes,
                read_limit: profile.read_limit,
                write_bytes: profile.total_write_bytes,
                write_limit: profile.write_limit,
            });
        }

        tokio::time::sleep(tokio::time::Duration::from_millis(5)).await;
    }

    for entry in &state_diff.entries {
        let _ = sender.send(TraceStreamMessage::StateDiffEntry {
            key: entry.key.clone(),
            before: entry.before.clone(),
            after: entry.after.clone(),
            change_type: format!("{:?}", entry.change_type),
        });
    }

    if !result.diagnostic_events.is_empty() {
        use grat_core::decode::auth::scval_to_readable_string;

        let diagnostic_messages: Vec<DiagnosticEventMessage> =
            grat_core::decode::walk_diagnostic_events(&result.diagnostic_events)
                .into_iter()
                .enumerate()
                .map(|(idx, event)| DiagnosticEventMessage {
                    event_type: event.kind.to_string().to_lowercase(),
                    topics: event.topics.iter().map(scval_to_readable_string).collect(),
                    data: std::collections::HashMap::from([(
                        "value".to_string(),
                        scval_to_readable_string(&event.data),
                    )]),
                    timeline_position: idx,
                })
                .collect();
        let _ = sender.send(TraceStreamMessage::DiagnosticEvents {
            events: diagnostic_messages,
        });
    }

    let duration_ms = start.elapsed().as_millis() as u64;
    let _ = sender.send(TraceStreamMessage::TraceCompleted {
        total_nodes: node_count,
        duration_ms,
    });

    Ok(())
}
