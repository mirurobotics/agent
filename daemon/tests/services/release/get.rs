// standard crates
use std::sync::Arc;

// internal crates
use crate::mocks::{
    backend::{PanicBackend, StubBackend},
    http_client::network_err,
};
use crate::services::release::service_fixture::setup;
use backend_api::models as backend_client;
use miru_daemon::authn::errors::{AuthnErr, MockError as AuthnMockError};
use miru_daemon::disk::Releases;
use miru_daemon::filesys::Overwrite;
use miru_daemon::http::errors::{HTTPErr, RequestFailed};
use miru_daemon::http::request::Params as HttpParams;
use miru_daemon::models::{FileRule, Release};
use miru_daemon::services::errors::FileRulesNotExpandedErr;
use miru_daemon::services::release as rls_svc;
use miru_daemon::services::ServiceErr;
use miru_daemon::sync::errors::MockErr as SyncMockErr;
use miru_daemon::sync::SyncErr;

pub mod get_release {
    use super::*;

    #[tokio::test]
    async fn returns_release_by_id() {
        let stores = setup("get_rls_by_id").await;
        let rls = Release {
            id: "rls_1".to_string(),
            version: "1.0.0".to_string(),
            ..Default::default()
        };
        stores
            .rls
            .write(
                "rls_1".to_string(),
                rls.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        let result = rls_svc::get(
            &stores.rls,
            &stores.rules,
            &PanicBackend,
            "rls_1".to_string(),
        )
        .await
        .unwrap();
        assert_eq!(result.id, "rls_1");
        assert_eq!(result.version, "1.0.0");
    }
}

pub mod get_release_fallback {
    use super::*;

    #[tokio::test]
    async fn cache_hit_no_backend_call() {
        let stores = setup("fb_rls_cache_hit").await;
        let rls = Release {
            id: "rls_1".to_string(),
            version: "1.0.0".to_string(),
            ..Default::default()
        };
        stores
            .rls
            .write(
                "rls_1".to_string(),
                rls.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        let result = rls_svc::get(
            &stores.rls,
            &stores.rules,
            &PanicBackend,
            "rls_1".to_string(),
        )
        .await
        .unwrap();
        assert_eq!(result.id, "rls_1");
    }

    #[tokio::test]
    async fn cache_miss_backend_hit_caches_value() {
        let stores = setup("fb_rls_backend_hit").await;
        let backend_rls = backend_client::Release {
            id: "rls_1".to_string(),
            version: "1.0.0".to_string(),
            git_commit_id: Some("gc_1".to_string()),
            file_rules: Some(vec![]),
            ..Default::default()
        };
        let stub = StubBackend::new().with_release(Ok(backend_rls));

        let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string())
            .await
            .unwrap();
        assert_eq!(result.id, "rls_1");
        assert_eq!(result.version, "1.0.0");
        assert_eq!(stub.release_calls(), 1);

        let result2 = rls_svc::get(
            &stores.rls,
            &stores.rules,
            &PanicBackend,
            "rls_1".to_string(),
        )
        .await
        .unwrap();
        assert_eq!(result2.id, "rls_1");
    }

    #[tokio::test]
    async fn cache_read_failure_errors_without_backend_call() {
        let stores = setup("fb_rls_cache_read_failure").await;
        stores.rls.shutdown().await.unwrap();

        let result = rls_svc::get(
            &stores.rls,
            &stores.rules,
            &PanicBackend,
            "rls_1".to_string(),
        )
        .await;
        assert!(matches!(result, Err(ServiceErr::CacheErr(_))));
    }

    #[tokio::test]
    async fn cache_write_failure_still_returns_value() {
        let stores = setup("fb_rls_cache_write_failure").await;
        let rls_stor = Arc::new(stores.rls);
        let backend_rls = backend_client::Release {
            id: "rls_1".to_string(),
            file_rules: Some(vec![]),
            ..Default::default()
        };
        let stub = StubBackend::new()
            .with_release(Ok(backend_rls.clone()))
            .before_fetch({
                let rls_stor = rls_stor.clone();
                move || {
                    let rls_stor = rls_stor.clone();
                    async move { rls_stor.shutdown().await.unwrap() }
                }
            });

        let result = rls_svc::get(&rls_stor, &stores.rules, &stub, "rls_1".to_string()).await;
        assert_eq!(
            result.unwrap(),
            Release::from_backend(backend_rls, Vec::new())
        );

        let reopened = Releases::spawn(16, stores._dir.file("releases.json"), 1000)
            .await
            .unwrap()
            .handle;
        let cached = reopened.read_optional("rls_1".to_string()).await.unwrap();
        assert!(cached.is_none());
    }

    #[tokio::test]
    async fn cache_miss_backend_404_propagates_http_err() {
        let stores = setup("fb_rls_404").await;
        let err = ServiceErr::HTTPErr(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://test/cache-miss").meta().unwrap(),
            status: reqwest::StatusCode::NOT_FOUND,
            error: None,
            trace: miru_daemon::trace!(),
        }));
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::HTTPErr(HTTPErr::RequestFailed(_)))
        ));
    }

    #[tokio::test]
    async fn cache_miss_backend_500_returns_error() {
        let stores = setup("fb_rls_500").await;
        let err = ServiceErr::HTTPErr(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://test/cache-miss").meta().unwrap(),
            status: reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            error: None,
            trace: miru_daemon::trace!(),
        }));
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::HTTPErr(HTTPErr::RequestFailed(_)))
        ));
    }

    #[tokio::test]
    async fn cache_miss_backend_network_err_returns_error() {
        let stores = setup("fb_rls_network").await;
        let err = ServiceErr::HTTPErr(network_err());
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string()).await;
        assert!(matches!(result, Err(ServiceErr::HTTPErr(_))));
    }

    #[tokio::test]
    async fn cache_miss_token_err_propagates_authn_err() {
        let stores = setup("fb_rls_token").await;
        let err = ServiceErr::SyncErr(SyncErr::AuthnErr(AuthnErr::MockError(AuthnMockError {
            is_network_conn_err: false,
            trace: miru_daemon::trace!(),
        })));
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::SyncErr(SyncErr::AuthnErr(_)))
        ));
    }

    #[tokio::test]
    async fn cache_miss_non_authn_sync_err_propagates() {
        let stores = setup("fb_rls_sync_err").await;
        let err = ServiceErr::SyncErr(SyncErr::MockErr(SyncMockErr {
            is_network_conn_err: false,
        }));
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get(&stores.rls, &stores.rules, &stub, "rls_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::SyncErr(SyncErr::MockErr(_)))
        ));
    }
}

#[path = "get_fallback_file_rules.rs"]
mod fallback_file_rules;
