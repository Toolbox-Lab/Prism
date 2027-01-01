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
