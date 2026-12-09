use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use memo_registry::http::{App, api, probes};
use memo_registry::store::Store;
use serde_json::{Value, json};
use tower::ServiceExt;

const A: &str = "62GY7IB-6KZM3EF-QSW27AR-TIHUYMC-QIA666O-ZX6QW7X-GNYHWYT-C5CTMAQ";
const B: &str = "I4C5FXY-2YVTGVK-ABGQMUK-Z5YSIAV-MNDQZOP-DKINXNJ-PTEWOCN-VLNHJAR";
const START: i64 = 1_796_000_000;

struct Harness {
    clock: Arc<AtomicI64>,
    api: Router,
    probes: Router,
}

impl Harness {
    fn new(store: Store) -> Harness {
        let clock = Arc::new(AtomicI64::new(START));
        let time = clock.clone();
        let app = Arc::new(App {
            store,
            clock: Box::new(move || time.load(Ordering::SeqCst)),
        });
        Harness {
            clock,
            api: api(app.clone()),
            probes: probes(app),
        }
    }

    fn advance(&self, seconds: i64) {
        self.clock.fetch_add(seconds, Ordering::SeqCst);
    }

    async fn send(
        &self,
        router: &Router,
        request: Request<Body>,
    ) -> (StatusCode, Option<String>, Value) {
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .map(|value| value.to_str().unwrap().to_string());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, content_type, body)
    }

    async fn put(&self, id: &str, body: &str) -> (StatusCode, Option<String>, Value) {
        let request = Request::put(format!("/devices/{id}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        self.send(&self.api, request).await
    }

    async fn call(&self, method: Method, path: &str) -> (StatusCode, Option<String>, Value) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap();
        self.send(&self.api, request).await
    }

    async fn ids(&self) -> Vec<String> {
        let (_, _, body) = self.call(Method::GET, "/devices").await;
        body["devices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|device| device["deviceId"].as_str().unwrap().to_string())
            .collect()
    }
}

fn harness() -> Harness {
    Harness::new(Store::in_memory().unwrap())
}

const LINUX: &str = r#"{"platform": "linux", "addresses": ["dynamic"]}"#;

#[tokio::test]
async fn registering_creates_then_refreshes() {
    let h = harness();
    let (status, _, body) = h.put(B, LINUX).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        body,
        json!({"deviceId": B, "platform": "linux", "addresses": ["dynamic"], "lastSeen": "2026-11-30T00:53:20Z"})
    );

    h.advance(60);
    let (status, _, body) = h
        .put(
            B,
            r#"{"platform": "server", "addresses": ["tcp://sync.example.org:22000"]}"#,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["platform"], "server");
    assert_eq!(body["addresses"], json!(["tcp://sync.example.org:22000"]));
    assert_eq!(body["lastSeen"], "2026-11-30T00:54:20Z");
}

#[tokio::test]
async fn a_new_registration_points_at_its_resource() {
    let h = harness();
    let request = Request::put(format!("/devices/{B}"))
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .body(Body::from(LINUX))
        .unwrap();
    let response = h.api.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        response.headers()[header::LOCATION],
        format!("/devices/{B}").as_str()
    );
}

#[tokio::test]
async fn the_list_is_sorted_and_hides_expired_devices() {
    let h = harness();
    h.put(B, LINUX).await;
    h.advance(1800);
    h.put(A, LINUX).await;
    assert_eq!(h.ids().await, [A, B]);

    h.advance(1800);
    assert_eq!(h.ids().await, [A]);

    let (status, _, _) = h.put(B, LINUX).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "an expired device registers anew"
    );
    assert_eq!(h.ids().await, [A, B]);
}

#[tokio::test]
async fn deleting_removes_live_devices_only() {
    let h = harness();
    h.put(A, LINUX).await;
    h.put(B, LINUX).await;

    let (status, _, body) = h.call(Method::DELETE, &format!("/devices/{A}")).await;
    assert_eq!((status, body), (StatusCode::NO_CONTENT, Value::Null));
    assert_eq!(h.ids().await, [B]);

    let (status, content_type, body) = h.call(Method::DELETE, &format!("/devices/{A}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["type"], "/problems/not-found");

    h.advance(3600);
    let (status, _, _) = h.call(Method::DELETE, &format!("/devices/{B}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "expired devices are gone");
}

#[tokio::test]
async fn malformed_device_ids_are_rejected() {
    let h = harness();
    for id in [
        &B.to_lowercase(),
        &B.replace('-', ""),
        "P56IOI7-MZJNU2Y",
        &B.replace('P', "1"),
    ] {
        let (status, content_type, body) = h.put(id, LINUX).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{id}");
        assert_eq!(content_type.as_deref(), Some("application/problem+json"));
        assert_eq!(body["type"], "/problems/invalid-device-id");
        assert_eq!(body["instance"], format!("/devices/{id}"));
    }
    let (status, _, body) = h.call(Method::DELETE, "/devices/nope").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["type"], "/problems/invalid-device-id");
}

#[tokio::test]
async fn invalid_bodies_are_rejected() {
    let h = harness();
    let long = format!(
        r#"{{"platform": "linux", "addresses": ["tcp://{}"]}}"#,
        "a".repeat(2048)
    );
    let many = format!(
        r#"{{"platform": "linux", "addresses": [{}]}}"#,
        (0..33)
            .map(|port| format!("\"tcp://h:{port}\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    for body in [
        "not json",
        r#"{"platform": "linux"}"#,
        r#"{"platform": "windows", "addresses": ["dynamic"]}"#,
        r#"{"platform": "linux", "addresses": ["dynamic"], "name": "laptop"}"#,
        r#"{"platform": "linux", "addresses": []}"#,
        r#"{"platform": "linux", "addresses": ["dynamic", "dynamic"]}"#,
        r#"{"platform": "linux", "addresses": ["http://h:22000"]}"#,
        r#"{"platform": "linux", "addresses": ["tcp://h :22000"]}"#,
        r#"{"platform": "linux", "addresses": ["tcp://"]}"#,
        &long,
        &many,
    ] {
        let (status, _, response) = h.put(B, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(response["type"], "/problems/invalid-body", "{body}");
    }
    assert!(h.ids().await.is_empty());
}

#[tokio::test]
async fn bodies_must_be_json() {
    let h = harness();
    let request = Request::put(format!("/devices/{B}"))
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(LINUX))
        .unwrap();
    let (status, content_type, body) = h.send(&h.api, request).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["status"], 415);
}

#[tokio::test]
async fn unknown_routes_and_methods_answer_with_problems() {
    let h = harness();
    let (status, content_type, body) = h.call(Method::GET, "/nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["type"], "about:blank");

    let (status, _, body) = h.call(Method::POST, "/devices").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(body["title"], "Method Not Allowed");

    let (status, _, _) = h.call(Method::GET, "/healthz").await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the probe stays off the API port"
    );
}

#[tokio::test]
async fn the_probe_port_reports_health() {
    let h = harness();
    let request = Request::get("/healthz").body(Body::empty()).unwrap();
    let (status, _, body) = h.send(&h.probes, request).await;
    assert_eq!((status, body), (StatusCode::OK, json!({"status": "ok"})));

    let request = Request::get("/devices").body(Body::empty()).unwrap();
    let (status, _, _) = h.send(&h.probes, request).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the API stays off the probe port"
    );
}

#[tokio::test]
async fn registrations_survive_a_restart_and_purge_drops_expired_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.db");
    {
        let h = Harness::new(Store::open(&path).unwrap());
        h.put(A, LINUX).await;
        h.advance(1800);
        h.put(B, LINUX).await;
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.list(START + 1800).unwrap().len(), 2);
    assert_eq!(store.purge(START + 3600).unwrap(), 1);
    assert_eq!(store.list(START).unwrap().len(), 1);
}
