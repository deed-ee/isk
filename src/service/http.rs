use super::{Contract, Operation};
use axum::body::to_bytes;
use axum::extract::{Path, Request, State};
use axum::http::{header, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::de::{Error, MapAccess, Visitor};
use serde::Deserializer;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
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

// Parsing directly into a map would silently keep the last duplicate.
struct Fields;

impl<'de> Visitor<'de> for Fields {
    type Value = BTreeMap<String, Value>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut fields = BTreeMap::new();
        while let Some((name, value)) = map.next_entry()? {
            if fields.insert(name, value).is_some() {
                return Err(A::Error::custom("duplicate field"));
            }
        }
        Ok(fields)
    }
}

fn arguments(op: &Operation, bytes: &[u8]) -> Result<Vec<String>, Failure> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let mut fields = decoder
        .deserialize_map(Fields)
        .and_then(|fields| decoder.end().map(|_| fields))
        .map_err(|e| error(StatusCode::BAD_REQUEST, e.to_string()))?;
    let invalid = |msg| error(StatusCode::UNPROCESSABLE_ENTITY, msg);
    let mut args = Vec::new();
    for param in &op.parameters {
        let name = &param.name;
        let value = fields
            .remove(name)
            .ok_or_else(|| invalid(format!("missing field `{name}`")))?;
        if param.boolean {
            let flag = value
                .as_bool()
                .ok_or_else(|| invalid(format!("`{name}` must be boolean")))?;
            args.push(flag.to_string());
        } else {
            let n = value
                .as_u64()
                .ok_or_else(|| invalid(format!("`{name}` must be a u64 integer")))?;
            if let Some([min, max]) = param.bounds {
                if !(min..=max).contains(&n) {
                    return Err(invalid(format!("`{name}` must be in {min}..={max}")));
                }
            }
            args.push(n.to_string());
        }
    }
    if let Some(name) = fields.keys().next() {
        return Err(invalid(format!("unknown field `{name}`")));
    }
    Ok(args)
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
    let args = arguments(op, &body)?;
    let _slot = host
        .slots
        .try_acquire()
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "all workers busy"))?;
    let mut command = Command::new(&host.worker);
    command
        .arg(name)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let failed = || error(StatusCode::INTERNAL_SERVER_ERROR, "ISK handler failed");
    let child = command.spawn().map_err(|_| failed())?;
    let output = timeout(Duration::from_secs(2), child.wait_with_output())
        .await
        .map_err(|_| error(StatusCode::GATEWAY_TIMEOUT, "ISK handler timed out"))?
        .map_err(|_| failed())?;
    if !output.status.success() {
        return Err(failed());
    }
    let value: Value = serde_json::from_slice(&output.stdout).map_err(|_| failed())?;
    if (op.boolean && !value.is_boolean()) || (!op.boolean && !value.is_u64()) {
        return Err(failed());
    }
    Ok(Json(json!({(op.result.as_str()):value})))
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
