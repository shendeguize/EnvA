//! Embedded asset and CORS policy tests.
//!
//! These assert stable DOM ids instead of JavaScript implementation strings so
//! refactors of the UI logic do not break the test suite.

use axum::http::{header, StatusCode, Uri};

use super::super::{is_allowed_origin_str, static_handler, Assets};

fn index_html() -> String {
    String::from_utf8(Assets::get("index.html").unwrap().data.into_owned()).unwrap()
}

#[test]
fn assets_contains_index_html() {
    assert!(Assets::get("index.html").is_some());
}

#[test]
fn assets_contains_icon_svg() {
    assert!(Assets::get("icon.svg").is_some());
}

#[test]
fn index_html_keeps_stable_dom_ids() {
    let index = index_html();
    for id in [
        "loginOverlay",
        "loginPassword",
        "loginPort",
        "settingsModal",
        "exportModal",
        "exportScope",
        "exportFormat",
        "exportPreview",
        "exportDownloadBtn",
        "exportSearchInput",
        "lanModal",
        "lanPairedList",
        "lanNearbyList",
        "lanPairCodeInput",
        "lanPreview",
        "lanDeviceName",
        "lanPushVault",
        "lanManualAddress",
        "bulkBar",
        "exportSelectionList",
        "mergeModal",
        "mergeTableBody",
        "mergeOverwriteBtn",
    ] {
        assert!(
            index.contains(&format!("id=\"{id}\"")),
            "index.html must keep DOM id #{id}"
        );
    }
}

#[test]
fn cors_accepts_only_local_hosts() {
    for origin in [
        "http://localhost",
        "http://localhost:8080",
        "http://127.0.0.1",
        "http://127.0.0.1:3000",
        "https://localhost:8443",
    ] {
        assert!(is_allowed_origin_str(origin), "{origin} must be allowed");
    }
}

#[test]
fn cors_rejects_remote_and_spoofed_origins() {
    for origin in [
        "http://localhost.evil.com",
        "http://evil.com",
        "http://127.0.0.1.evil.com",
        "http://192.168.1.1:8080",
        "http://localhost:abc",
        "file://localhost",
        "null",
        "",
    ] {
        assert!(!is_allowed_origin_str(origin), "{origin} must be rejected");
    }
}

#[tokio::test]
async fn static_handler_serves_index_for_root() {
    let response = static_handler(Uri::from_static("/")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/html"
    );
}

#[tokio::test]
async fn static_handler_falls_back_to_index_for_spa_routes() {
    let response = static_handler(Uri::from_static("/some/client/route")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/html"
    );
}
