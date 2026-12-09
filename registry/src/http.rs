use std::collections::HashSet;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{OriginalUri, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::store::{Device, Platform, Store};

const ADDRESS_SCHEMES: [&str; 7] = ["tcp", "tcp4", "tcp6", "quic", "quic4", "quic6", "relay"];
const MAX_ADDRESSES: usize = 32;
const MAX_ADDRESS_LENGTH: usize = 2048;

pub type Clock = Box<dyn Fn() -> i64 + Send + Sync>;

pub struct App {
    pub store: Store,
    pub clock: Clock,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    platform: Platform,
    addresses: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceView<'a> {
    device_id: &'a str,
    platform: Platform,
    addresses: &'a [String],
    last_seen: String,
}

impl<'a> From<&'a Device> for DeviceView<'a> {
    fn from(device: &'a Device) -> DeviceView<'a> {
        DeviceView {
            device_id: &device.id,
            platform: device.platform,
            addresses: &device.addresses,
            last_seen: jiff::Timestamp::from_second(device.last_seen)
                .expect("stored timestamps come from the clock")
                .to_string(),
        }
    }
}

struct Problem {
    status: StatusCode,
    kind: &'static str,
    title: &'static str,
    detail: Option<String>,
    instance: String,
}

impl Problem {
    fn new(status: StatusCode, kind: &'static str, title: &'static str, instance: &str) -> Problem {
        Problem {
            status,
            kind,
            title,
            detail: None,
            instance: instance.to_string(),
        }
    }

    fn generic(status: StatusCode, instance: &str) -> Problem {
        Problem::new(
            status,
            "about:blank",
            status.canonical_reason().unwrap_or("Error"),
            instance,
        )
    }

    fn detail(mut self, detail: impl Into<String>) -> Problem {
        self.detail = Some(detail.into());
        self
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let mut body = json!({
            "type": self.kind,
            "title": self.title,
            "status": self.status.as_u16(),
            "instance": self.instance,
        });
        if let Some(detail) = self.detail {
            body["detail"] = json!(detail);
        }
        (
            self.status,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/problem+json"),
            )],
            body.to_string(),
        )
            .into_response()
    }
}

fn internal(instance: &str, error: rusqlite::Error) -> Problem {
    Problem::generic(StatusCode::INTERNAL_SERVER_ERROR, instance).detail(error.to_string())
}

pub fn valid_device_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 8
        && groups.iter().all(|group| {
            group.len() == 7
                && group
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || (b'2'..=b'7').contains(&byte))
        })
}

fn valid_address(address: &str) -> bool {
    if address == "dynamic" {
        return true;
    }
    address.len() <= MAX_ADDRESS_LENGTH
        && address.split_once("://").is_some_and(|(scheme, rest)| {
            ADDRESS_SCHEMES.contains(&scheme)
                && !rest.is_empty()
                && !rest.chars().any(char::is_whitespace)
        })
}

fn check_addresses(addresses: &[String]) -> Result<(), String> {
    if addresses.is_empty() || addresses.len() > MAX_ADDRESSES {
        return Err(format!("addresses must hold 1 to {MAX_ADDRESSES} entries"));
    }
    if let Some(bad) = addresses.iter().find(|address| !valid_address(address)) {
        return Err(format!("invalid address {bad:?}"));
    }
    if addresses.iter().collect::<HashSet<_>>().len() != addresses.len() {
        return Err("addresses must be unique".to_string());
    }
    Ok(())
}

fn invalid_device_id(instance: &str) -> Problem {
    Problem::new(
        StatusCode::BAD_REQUEST,
        "/problems/invalid-device-id",
        "Invalid device ID",
        instance,
    )
    .detail("device ID must be 8 dash-separated groups of 7 characters A-Z, 2-7")
}

fn invalid_body(instance: &str, detail: String) -> Problem {
    Problem::new(
        StatusCode::BAD_REQUEST,
        "/problems/invalid-body",
        "Invalid request body",
        instance,
    )
    .detail(detail)
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"))
}

async fn list(State(app): State<Arc<App>>, OriginalUri(uri): OriginalUri) -> Response {
    match app.store.list((app.clock)()) {
        Ok(devices) => {
            let devices: Vec<DeviceView> = devices.iter().map(DeviceView::from).collect();
            axum::Json(json!({ "devices": devices })).into_response()
        }
        Err(error) => internal(uri.path(), error).into_response(),
    }
}

async fn register(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let instance = uri.path();
    if !valid_device_id(&id) {
        return invalid_device_id(instance).into_response();
    }
    if !is_json(&headers) {
        return Problem::generic(StatusCode::UNSUPPORTED_MEDIA_TYPE, instance)
            .detail("the body must be application/json")
            .into_response();
    }
    let registration: Registration = match serde_json::from_slice(&body) {
        Ok(registration) => registration,
        Err(error) => return invalid_body(instance, error.to_string()).into_response(),
    };
    if let Err(detail) = check_addresses(&registration.addresses) {
        return invalid_body(instance, detail).into_response();
    }
    let stored = app.store.register(
        &id,
        registration.platform,
        registration.addresses,
        (app.clock)(),
    );
    match stored {
        Ok((device, created)) => {
            let body = axum::Json(DeviceView::from(&device));
            if created {
                let location = HeaderValue::from_str(&format!("/devices/{id}"))
                    .expect("a valid device ID is a valid header value");
                (StatusCode::CREATED, [(header::LOCATION, location)], body).into_response()
            } else {
                body.into_response()
            }
        }
        Err(error) => internal(instance, error).into_response(),
    }
}

async fn delete(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let instance = uri.path();
    if !valid_device_id(&id) {
        return invalid_device_id(instance).into_response();
    }
    match app.store.delete(&id, (app.clock)()) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => Problem::new(
            StatusCode::NOT_FOUND,
            "/problems/not-found",
            "Device not found",
            instance,
        )
        .into_response(),
        Err(error) => internal(instance, error).into_response(),
    }
}

async fn not_found(OriginalUri(uri): OriginalUri) -> Response {
    Problem::generic(StatusCode::NOT_FOUND, uri.path()).into_response()
}

async fn method_not_allowed(OriginalUri(uri): OriginalUri) -> Response {
    Problem::generic(StatusCode::METHOD_NOT_ALLOWED, uri.path()).into_response()
}

async fn healthz(State(app): State<Arc<App>>, OriginalUri(uri): OriginalUri) -> Response {
    if app.store.healthy() {
        axum::Json(json!({ "status": "ok" })).into_response()
    } else {
        Problem::generic(StatusCode::SERVICE_UNAVAILABLE, uri.path())
            .detail("the database does not answer")
            .into_response()
    }
}

pub fn api(app: Arc<App>) -> Router {
    Router::new()
        .route("/devices", get(list))
        .route("/devices/{id}", axum::routing::put(register).delete(delete))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .with_state(app)
}

pub fn probes(app: Arc<App>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .with_state(app)
}
