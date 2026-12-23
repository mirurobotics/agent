// internal crates
use super::*;

#[tokio::test]
async fn fetch_release_constructs_url_and_expand_param() {
    let mock = MockClient::default();
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    backend.fetch_release("rls_1").await.unwrap();

    let expected = CapturedRequest {
        call: Call::GetRelease,
        method: reqwest::Method::GET,
        path: "/releases/rls_1".to_string(),
        url: "http://mock/releases/rls_1".to_string(),
        query: vec![("expand".to_string(), "file_rules".to_string())],
        body: None,
        token: Some("test-token".to_string()),
    };
    assert_eq!(mock.requests(), vec![expected]);
}

#[tokio::test]
async fn fetch_release_returns_deserialized_value() {
    let mock = MockClient::default();
    mock.set_get_release(|| {
        Ok(backend_client::Release {
            id: "rls_1".to_string(),
            version: "1.2.3".to_string(),
            git_commit_id: Some("gc_1".to_string()),
            ..Default::default()
        })
    });
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    let rls = backend.fetch_release("rls_1").await.unwrap();
    assert_eq!(rls.id, "rls_1");
    assert_eq!(rls.version, "1.2.3");
    assert_eq!(rls.git_commit_id, Some("gc_1".to_string()));
}

#[tokio::test]
async fn fetch_release_token_failure_returns_sync_err() {
    let mock = MockClient::default();
    let token_mngr = StubTokenManager::err(AuthnErr::MockError(AuthnMockError {
        is_network_conn_err: false,
        trace: miru_daemon::trace!(),
    }));
    let backend = HttpBackend::new(&mock, &token_mngr);

    let result = backend.fetch_release("rls_1").await;
    assert!(matches!(
        result,
        Err(ServiceErr::SyncErr(SyncErr::AuthnErr(AuthnErr::MockError(
            _
        ))))
    ));
    assert!(mock.requests().is_empty());
}

#[tokio::test]
async fn fetch_release_404_propagates_as_request_failed() {
    let mock = MockClient::default();
    mock.set_get_release(|| {
        Err(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://mock/releases/rls_1")
                .meta()
                .unwrap(),
            status: reqwest::StatusCode::NOT_FOUND,
            error: None,
            trace: miru_daemon::trace!(),
        }))
    });
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    let result = backend.fetch_release("rls_1").await;
    let err = result.expect_err("expected 404 to propagate as error");
    match err {
        ServiceErr::HTTPErr(HTTPErr::RequestFailed(failure)) => {
            assert_eq!(failure.status, reqwest::StatusCode::NOT_FOUND);
        }
        other => panic!("expected ServiceErr::HTTPErr(RequestFailed), got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn fetch_release_retry_recovers_from_network_error() {
    let mock = MockClient::default();
    let counter = AtomicUsize::new(0);
    mock.set_get_release(move || {
        let call_index = counter.fetch_add(1, Ordering::SeqCst);
        if call_index < 2 {
            Err(network_err())
        } else {
            Ok(backend_client::Release {
                id: "rls_1".to_string(),
                ..Default::default()
            })
        }
    });
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    let rls = backend.fetch_release("rls_1").await.unwrap();
    assert_eq!(rls.id, "rls_1");
    assert_eq!(mock.call_count(Call::GetRelease), 3);
}

#[tokio::test]
async fn fetch_git_commit_constructs_url_no_expand() {
    let mock = MockClient::default();
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    backend.fetch_git_commit("gc_1").await.unwrap();

    let expected = CapturedRequest {
        call: Call::GetGitCommit,
        method: reqwest::Method::GET,
        path: "/git_commits/gc_1".to_string(),
        url: "http://mock/git_commits/gc_1".to_string(),
        query: vec![],
        body: None,
        token: Some("test-token".to_string()),
    };
    assert_eq!(mock.requests(), vec![expected]);
}

#[tokio::test]
async fn fetch_git_commit_returns_deserialized_value() {
    let mock = MockClient::default();
    mock.set_get_git_commit(|| {
        Ok(backend_client::GitCommit {
            id: "gc_1".to_string(),
            sha: "abc123".to_string(),
            message: "initial commit".to_string(),
            ..Default::default()
        })
    });
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    let git_commit = backend.fetch_git_commit("gc_1").await.unwrap();
    assert_eq!(git_commit.id, "gc_1");
    assert_eq!(git_commit.sha, "abc123");
    assert_eq!(git_commit.message, "initial commit");
}

#[tokio::test]
async fn fetch_git_commit_token_failure_returns_sync_err() {
    let mock = MockClient::default();
    let token_mngr = StubTokenManager::err(AuthnErr::MockError(AuthnMockError {
        is_network_conn_err: false,
        trace: miru_daemon::trace!(),
    }));
    let backend = HttpBackend::new(&mock, &token_mngr);

    let result = backend.fetch_git_commit("gc_1").await;
    assert!(matches!(
        result,
        Err(ServiceErr::SyncErr(SyncErr::AuthnErr(AuthnErr::MockError(
            _
        ))))
    ));
    assert!(mock.requests().is_empty());
}

#[tokio::test]
async fn fetch_git_commit_404_propagates_as_request_failed() {
    let mock = MockClient::default();
    mock.set_get_git_commit(|| {
        Err(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://mock/git_commits/gc_1")
                .meta()
                .unwrap(),
            status: reqwest::StatusCode::NOT_FOUND,
            error: None,
            trace: miru_daemon::trace!(),
        }))
    });
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    let result = backend.fetch_git_commit("gc_1").await;
    let err = result.expect_err("expected 404 to propagate as error");
    match err {
        ServiceErr::HTTPErr(HTTPErr::RequestFailed(failure)) => {
            assert_eq!(failure.status, reqwest::StatusCode::NOT_FOUND);
        }
        other => panic!("expected ServiceErr::HTTPErr(RequestFailed), got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn fetch_git_commit_retry_recovers_from_network_error() {
    let mock = MockClient::default();
    let counter = AtomicUsize::new(0);
    mock.set_get_git_commit(move || {
        let call_index = counter.fetch_add(1, Ordering::SeqCst);
        if call_index < 2 {
            Err(network_err())
        } else {
            Ok(backend_client::GitCommit {
                id: "gc_1".to_string(),
                ..Default::default()
            })
        }
    });
    let token_mngr = StubTokenManager::ok("test-token");
    let backend = HttpBackend::new(&mock, &token_mngr);

    let git_commit = backend.fetch_git_commit("gc_1").await.unwrap();
    assert_eq!(git_commit.id, "gc_1");
    assert_eq!(mock.call_count(Call::GetGitCommit), 3);
}
