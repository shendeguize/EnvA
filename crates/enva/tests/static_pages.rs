use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn embedded_ui_contains_selection_controls_for_import_and_export() {
    let html = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("web")
            .join("index.html"),
    )
    .unwrap();

    assert!(html.contains("id=\"exportSelectionList\""));
    assert!(html.contains("id=\"exportSelectionSummary\""));
    assert!(html.contains("id=\"exportSearchInput\""));
    assert!(html.contains("id=\"exportTagFilterBtn\""));
    assert!(html.contains("id=\"exportTagFilterDropdown\""));
    assert!(html.contains("id=\"importConflictSummary\""));
    assert!(html.contains("handleExportSearchInput()"));
    assert!(html.contains("toggleExportTagFilter()"));
    assert!(html.contains("setAllImportRows(true)"));
    assert!(html.contains("setAllExportRows(true)"));
    assert!(html.contains("Replace existing"));
    assert!(html.contains("copySecretValue("));
}

#[test]
fn embedded_ui_contains_remote_action_layout_hooks() {
    let html = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("web")
            .join("index.html"),
    )
    .unwrap();

    assert!(html.contains("class=\"remote-option-list\""));
    assert!(html.contains("class=\"remote-option-copy\""));
    assert!(html.contains("id=\"remoteActionError\""));
}

#[test]
fn embedded_ui_contains_reorder_guard_and_flush_layout_hooks() {
    let html = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("web")
            .join("index.html"),
    )
    .unwrap();

    assert!(html.contains("grid-template-rows:auto 1fr;"));
    assert!(html.contains("min-height:56px;"));
    assert!(html.contains("Clear search to reorder secrets"));
}

#[test]
fn demo_page_contains_matching_selection_controls() {
    let html = fs::read_to_string(repo_root().join("site").join("demo.html")).unwrap();

    assert!(html.contains("id=\"exportSelectionList\""));
    assert!(html.contains("id=\"exportSelectionSummary\""));
    assert!(html.contains("id=\"exportSearchInput\""));
    assert!(html.contains("id=\"exportTagFilterBtn\""));
    assert!(html.contains("id=\"exportTagFilterDropdown\""));
    assert!(html.contains("id=\"importConflictSummary\""));
    assert!(html.contains("handleExportSearchInput()"));
    assert!(html.contains("toggleExportTagFilter()"));
    assert!(html.contains("setAllImportRows(true)"));
    assert!(html.contains("setAllExportRows(true)"));
    assert!(html.contains("Replace existing"));
    assert!(html.contains("copySecretValue("));
}

#[test]
fn static_site_pages_include_csp_and_referrer_policy() {
    for page in ["index.html", "demo.html"] {
        let html = fs::read_to_string(repo_root().join("site").join(page)).unwrap();
        assert!(
            html.contains("http-equiv=\"Content-Security-Policy\""),
            "{page} is missing a Content-Security-Policy meta tag"
        );
        assert!(
            html.contains("<meta name=\"referrer\" content=\"no-referrer\">"),
            "{page} is missing the no-referrer meta policy"
        );
    }
}

#[test]
fn site_publishes_security_txt_contact() {
    let txt = fs::read_to_string(repo_root().join("site").join("security.txt")).unwrap();
    assert!(txt.contains("Contact: https://github.com/shendeguize/EnvA/security/advisories/new"));
    assert!(txt.contains("Canonical: https://shendeguize.github.io/EnvA/security.txt"));
    assert!(txt.contains("Expires:"));
}

#[test]
fn embedded_ui_contains_logout_cleanup_and_session_epoch_guards() {
    let html = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("web")
            .join("index.html"),
    )
    .unwrap();

    assert!(html.contains("let sessionEpoch = 0;"));
    assert!(html.contains("sessionEpoch += 1;"));
    assert!(html.contains("exportPreviewState = { text: '', scope: 'all', format: 'env' };"));
    assert!(html.contains("LAN_PREVIEW = null;"));
    assert!(html.contains("remotePreviewData = null;"));
    assert!(html.contains("if (epoch !== sessionEpoch) return;"));
}
