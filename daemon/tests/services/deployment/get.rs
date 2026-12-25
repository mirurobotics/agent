// standard crates
use std::sync::Arc;

// internal crates
use crate::mocks::{
    backend::{PanicBackend, StubBackend},
    http_client::network_err,
};
use crate::services::deployment::service_fixture::{make_deployment, setup, Fixture};
use backend_api::models as backend_client;
use miru_daemon::authn::errors::{AuthnErr, MockError as AuthnMockError};
use miru_daemon::disk::Deployments;
use miru_daemon::filesys::Overwrite;
use miru_daemon::http::errors::{HTTPErr, RequestFailed};
use miru_daemon::http::request::Params as HttpParams;
use miru_daemon::models::{Deployment, DplActivity, DplErrStatus, DplTarget};
use miru_daemon::services::deployment as dpl_svc;
use miru_daemon::services::ServiceErr;
use miru_daemon::sync::errors::MockErr as SyncMockErr;
use miru_daemon::sync::SyncErr;

// external crates
use chrono::{DateTime, Utc};

pub mod get_deployment {
    use super::*;

    #[tokio::test]
    async fn returns_deployment_by_id() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("get_dpl_by_id").await;
        let dpl = make_deployment("dpl_1", DplActivity::Deployed);
        dpl_stor
            .write(
                "dpl_1".to_string(),
                dpl.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        let result = dpl_svc::get(&dpl_stor, &PanicBackend, "dpl_1".to_string())
            .await
            .unwrap();
        assert_eq!(result.id, "dpl_1");
        assert_eq!(result.activity_status, DplActivity::Deployed);
    }
}

pub mod get_deployment_fallback {
    use super::*;

    #[tokio::test]
    async fn cache_hit_no_backend_call() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_cache_hit").await;
        let dpl = make_deployment("dpl_1", DplActivity::Deployed);
        dpl_stor
            .write(
                "dpl_1".to_string(),
                dpl.clone(),
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        let result = dpl_svc::get(&dpl_stor, &PanicBackend, "dpl_1".to_string())
            .await
            .unwrap();
        assert_eq!(result.id, "dpl_1");
    }

    #[tokio::test]
    async fn cache_miss_backend_hit_caches_value() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_backend_hit").await;
        let backend_dpl = backend_client::Deployment {
            id: "dpl_1".to_string(),
            description: "test".to_string(),
            device_id: "dvc_1".to_string(),
            release_id: "rls_1".to_string(),
            config_instances: Some(vec![backend_client::ConfigInstance {
                id: "cfg_1".to_string(),
                ..Default::default()
            }]),
            ..Default::default()
        };
        let stub = StubBackend::new().with_deployment(Ok(backend_dpl));

        let expected = Deployment {
            id: "dpl_1".to_string(),
            description: "test".to_string(),
            activity_status: DplActivity::Drifted,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Staged,
            device_id: "dvc_1".to_string(),
            release_id: "rls_1".to_string(),
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            updated_at: DateTime::<Utc>::UNIX_EPOCH,
            attempts: 0,
            cooldown_ends_at: DateTime::<Utc>::UNIX_EPOCH,
            deployed_at: None,
            archived_at: None,
            config_instance_ids: vec!["cfg_1".to_string()],
        };
        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string())
            .await
            .unwrap();
        assert_eq!(result, expected);
        assert_eq!(stub.deployment_calls(), 1);

        let result2 = dpl_svc::get(&dpl_stor, &PanicBackend, "dpl_1".to_string())
            .await
            .unwrap();
        assert_eq!(result2, expected);
    }

    #[tokio::test]
    async fn cache_miss_backend_404_propagates_http_err() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_404").await;
        let err = ServiceErr::HTTPErr(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://test/cache-miss").meta().unwrap(),
            status: reqwest::StatusCode::NOT_FOUND,
            error: None,
            trace: miru_daemon::trace!(),
        }));
        let stub = StubBackend::new().with_deployment(Err(err));

        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::HTTPErr(HTTPErr::RequestFailed(_)))
        ));
    }

    #[tokio::test]
    async fn cache_miss_backend_500_returns_error() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_500").await;
        let err = ServiceErr::HTTPErr(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://test/cache-miss").meta().unwrap(),
            status: reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            error: None,
            trace: miru_daemon::trace!(),
        }));
        let stub = StubBackend::new().with_deployment(Err(err));

        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::HTTPErr(HTTPErr::RequestFailed(_)))
        ));
    }

    #[tokio::test]
    async fn cache_miss_backend_network_err_returns_error() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_network").await;
        let err = ServiceErr::HTTPErr(network_err());
        let stub = StubBackend::new().with_deployment(Err(err));

        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string()).await;
        assert!(matches!(result, Err(ServiceErr::HTTPErr(_))));
    }

    #[tokio::test]
    async fn cache_miss_token_err_propagates_authn_err() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_token").await;
        let err = ServiceErr::SyncErr(SyncErr::AuthnErr(AuthnErr::MockError(AuthnMockError {
            is_network_conn_err: false,
            trace: miru_daemon::trace!(),
        })));
        let stub = StubBackend::new().with_deployment(Err(err));

        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::SyncErr(SyncErr::AuthnErr(_)))
        ));
    }

    #[tokio::test]
    async fn cache_miss_non_authn_sync_err_propagates() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_sync_err").await;
        let err = ServiceErr::SyncErr(SyncErr::MockErr(SyncMockErr {
            is_network_conn_err: false,
        }));
        let stub = StubBackend::new().with_deployment(Err(err));

        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::SyncErr(SyncErr::MockErr(_)))
        ));
    }

    #[tokio::test]
    async fn cache_read_failure_errors_without_backend_call() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_cache_read_failure").await;
        dpl_stor.shutdown().await.unwrap();

        let result = dpl_svc::get(&dpl_stor, &PanicBackend, "dpl_1".to_string()).await;
        assert!(matches!(result, Err(ServiceErr::CacheErr(_))));
    }

    #[tokio::test]
    async fn cache_write_failure_still_returns_value() {
        let Fixture { dir, dpl_stor } = setup("fb_dpl_cache_write_failure").await;
        let dpl_stor = Arc::new(dpl_stor);
        let backend_dpl = backend_client::Deployment {
            id: "dpl_1".to_string(),
            config_instances: Some(vec![]),
            ..Default::default()
        };
        let stub = StubBackend::new()
            .with_deployment(Ok(backend_dpl.clone()))
            .stopping_before_fetch(&dpl_stor);

        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string()).await;
        assert_eq!(
            result.unwrap(),
            Deployment::from_backend(backend_dpl, Vec::new())
        );

        let reopened = Deployments::spawn(16, dir.file("deployments.json"), 1000)
            .await
            .unwrap()
            .handle;
        let cached = reopened.read_optional("dpl_1".to_string()).await.unwrap();
        assert!(cached.is_none());
    }

    #[tokio::test]
    async fn cache_miss_backend_missing_cfg_insts_is_sync_err() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("fb_dpl_missing_cfg_insts").await;
        let backend_dpl = backend_client::Deployment {
            id: "dpl_1".to_string(),
            description: "test".to_string(),
            device_id: "dvc_1".to_string(),
            release_id: "rls_1".to_string(),
            config_instances: None,
            ..Default::default()
        };
        let stub = StubBackend::new().with_deployment(Ok(backend_dpl));

        let result = dpl_svc::get(&dpl_stor, &stub, "dpl_1".to_string()).await;
        assert!(matches!(
            result,
            Err(ServiceErr::SyncErr(SyncErr::CfgInstsNotExpanded(_)))
        ));
    }
}

pub mod dirty_flag_predicate {
    use super::*;

    // `get()` reaches this predicate only in a write race, so the test goes through storage.
    #[tokio::test]
    async fn cache_deployment_preserves_dirty_flag_on_overwrite() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("dirty_flag_predicate").await;

        seed(&dpl_stor, "dpl_1", true).await;
        assert!(
            is_dirty(&dpl_stor, "dpl_1").await,
            "seeded entry should be dirty"
        );

        overwrite(&dpl_stor, "dpl_1").await;
        assert!(
            is_dirty(&dpl_stor, "dpl_1").await,
            "dirty flag should be preserved when old entry was dirty"
        );

        seed(&dpl_stor, "dpl_2", false).await;
        assert!(
            !is_dirty(&dpl_stor, "dpl_2").await,
            "seeded entry should not be dirty"
        );

        overwrite(&dpl_stor, "dpl_2").await;
        assert!(
            !is_dirty(&dpl_stor, "dpl_2").await,
            "dirty flag should remain false when old entry was not dirty"
        );
    }

    async fn seed(dpl_stor: &Deployments, id: &str, is_dirty: bool) {
        let dpl = make_deployment(id, DplActivity::Deployed);
        dpl_stor
            .write(id.to_string(), dpl, move |_, _| is_dirty, Overwrite::Allow)
            .await
            .unwrap();
    }

    async fn is_dirty(dpl_stor: &Deployments, id: &str) -> bool {
        dpl_stor
            .read_entry_optional(id.to_string())
            .await
            .unwrap()
            .expect("entry should exist")
            .is_dirty
    }

    async fn overwrite(dpl_stor: &Deployments, id: &str) {
        let dpl = make_deployment(id, DplActivity::Deployed);
        dpl_stor
            .write(
                id.to_string(),
                dpl,
                |old, _| old.is_some_and(|entry| entry.is_dirty),
                Overwrite::Allow,
            )
            .await
            .unwrap();
    }
}
