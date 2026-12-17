use super::{runtime, Contract};
use axum::body::to_bytes;
use axum::extract::{Path, Request, State};
use axum::http::{header, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::timeout;

struct Host {
    contract: Contract,
    worker: PathBuf,
    slots: Semaphore,
}

type Failure = (StatusCode, Json<Value>);

fn error(status: StatusCode, message: impl Into<String>) -> Failure {
    (status, Json(json!({"error":message.into()})))
}

async fn invoke(
    State(host): State<Arc<Host>>,
    Path(name): Path<String>,
    request: Request,
) -> Result<Json<Value>, Failure> {
    let op = host
        .contract
        .get(&name)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "unknown operation"))?;
    let batch = request.uri().path().starts_with("/batch/");
    if batch && op.batch_max.is_none() {
        return Err(error(StatusCode::NOT_FOUND, "batch not enabled"));
    }
    if !request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.split(';').next())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"))
    {
        return Err(error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "expected application/json",
        ));
    }
    let body = timeout(Duration::from_secs(5), to_bytes(request.into_body(), 16384))
        .await
        .map_err(|_| error(StatusCode::REQUEST_TIMEOUT, "request body timed out"))?
        .map_err(|_| {
            error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "cannot read body within 16 KiB",
            )
        })?;
    let bad = |e: serde_json::Error| error(StatusCode::BAD_REQUEST, e.to_string());
    let rows = if batch {
        serde_json::from_slice(&body).map_err(bad)?
    } else {
        vec![serde_json::from_slice(&body).map_err(bad)?]
    };
    let _slot = host
        .slots
        .try_acquire()
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "all workers busy"))?;
    runtime::invoke(&host.worker, op, rows, batch)
        .await
        .map(Json)
        .map_err(|e| {
            let status = match e {
                runtime::Failure::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
                runtime::Failure::Timeout => StatusCode::GATEWAY_TIMEOUT,
                runtime::Failure::Worker => StatusCode::INTERNAL_SERVER_ERROR,
            };
            (status, Json(e.detail()))
        })
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => (),
                _ = tokio::signal::ctrl_c() => (),
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

pub(super) fn serve(
    address: SocketAddr,
    contract: Contract,
    worker: PathBuf,
) -> Result<(), String> {
    if !worker.is_file() || contract.is_empty() {
        return Err("missing service worker or operations".into());
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let spec = super::openapi(&contract);
        let app = Router::new()
            .route("/health", get(async || Json(json!({"ok":true}))))
            .route("/openapi.json", get(async move || Json(spec)))
            .route("/{name}", post(invoke))
            .route("/batch/{name}", post(invoke))
            .method_not_allowed_fallback(async || {
                error(StatusCode::METHOD_NOT_ALLOWED, "method not allowed")
            })
            .fallback(async || error(StatusCode::NOT_FOUND, "unknown route"))
            .with_state(Arc::new(Host {
                contract,
                worker,
                slots: Semaphore::new(16),
            }));
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .map_err(|e| format!("cannot bind {address}: {e}"))?;
        let bound = listener.local_addr().map_err(|e| e.to_string())?;
        println!("{}", json!({"listening":format!("http://{bound}")}));
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown())
            .await
            .map_err(|e| e.to_string())
    })
}
