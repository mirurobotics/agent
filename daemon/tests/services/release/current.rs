// internal crates
use crate::mocks::backend::{PanicBackend, StubBackend};
use crate::test_utils::filesys::dirs as test_dirs;
use backend_api::models as backend_client;
use miru_daemon::authn::errors::{AuthnErr, MockError as AuthnMockError};
use miru_daemon::disk::{Deployments, FileRules, Releases};
use miru_daemon::filesys::Overwrite;
use miru_daemon::http::errors::{HTTPErr, RequestFailed};
use miru_daemon::http::request::Params as HttpParams;
use miru_daemon::models::{Deployment, DplActivity, DplErrStatus, DplTarget, Release};
use miru_daemon::services::release as rls_svc;
use miru_daemon::services::ServiceErr;
use miru_daemon::sync::SyncErr;

// external crates
use chrono::{DateTime, Utc};

struct Stores {
    _dir: test_dirs::TempDir,
    dpl: Deployments,
    rls: Releases,
    rules: FileRules,
}

async fn setup(name: &str) -> Stores {
    let dir = test_dirs::temp(name).unwrap();
    let dpl_stor = Deployments::spawn(16, dir.file("deployments.json"), 1000)
        .await
        .unwrap()
        .handle;
    let rls_stor = Releases::spawn(16, dir.file("releases.json"), 1000)
        .await
        .unwrap()
        .handle;
    let fr_stor = FileRules::spawn(16, dir.file("file_rules.json"), 1000)
        .await
        .unwrap()
        .handle;
    Stores {
        _dir: dir,
        dpl: dpl_stor,
        rls: rls_stor,
        rules: fr_stor,
    }
}

pub mod get_current_release {
    use super::*;

    #[tokio::test]
    async fn returns_release_for_deployed_deployment() {
        let stores = setup("get_cur_rls").await;

        let rls = Release {
            id: "rls_1".to_string(),
            version: "2.0.0".to_string(),
            ..Default::default()
        };
        stores
            .rls
            .write("rls_1".to_string(), rls, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let dpl = Deployment {
            id: "dpl_1".to_string(),
            release_id: "rls_1".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            ..Default::default()
        };
        stores
            .dpl
            .write("dpl_1".to_string(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result = rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &PanicBackend)
            .await
            .unwrap();
        assert_eq!(result.id, "rls_1");
        assert_eq!(result.version, "2.0.0");
    }

    #[tokio::test]
    async fn no_deployed_deployment_returns_error() {
        let stores = setup("get_cur_rls_no_dpl").await;

        let result =
            rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &PanicBackend).await;
        assert!(matches!(result, Err(ServiceErr::CacheErr(_))));
    }

    #[tokio::test]
    async fn deployment_missing_release_returns_backend_error() {
        let stores = setup("get_cur_rls_missing").await;

        let dpl = Deployment {
            id: "dpl_1".to_string(),
            release_id: "rls_missing".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            ..Default::default()
        };
        stores
            .dpl
            .write("dpl_1".to_string(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let err = ServiceErr::HTTPErr(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://test/cache-miss").meta().unwrap(),
            status: reqwest::StatusCode::NOT_FOUND,
            error: None,
            trace: miru_daemon::trace!(),
        }));
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &stub).await;
        assert!(matches!(
            result,
            Err(ServiceErr::HTTPErr(HTTPErr::RequestFailed(_)))
        ));
    }

    #[tokio::test]
    async fn multiple_deployed_deployments_returns_error() {
        let stores = setup("get_cur_rls_multi_dpl").await;

        let dpl_a = Deployment {
            id: "dpl_a".to_string(),
            release_id: "rls_1".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            ..Default::default()
        };
        stores
            .dpl
            .write("dpl_a".to_string(), dpl_a, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let dpl_b = Deployment {
            id: "dpl_b".to_string(),
            release_id: "rls_1".to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            ..Default::default()
        };
        stores
            .dpl
            .write("dpl_b".to_string(), dpl_b, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result =
            rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &PanicBackend).await;
        assert!(matches!(result, Err(ServiceErr::CacheErr(_))));
    }
}

pub mod get_current_release_fallback {
    use super::*;

    #[tokio::test]
    async fn release_cached_no_backend_call() {
        let stores = setup("fb_cur_rls_cached").await;

        let rls = Release {
            id: "rls_1".to_string(),
            version: "3.0.0".to_string(),
            ..Default::default()
        };
        stores
            .rls
            .write("rls_1".to_string(), rls, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let dpl = make_deployed("rls_1");
        stores
            .dpl
            .write("dpl_1".to_string(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result = rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &PanicBackend)
            .await
            .unwrap();
        assert_eq!(result.id, "rls_1");
        assert_eq!(result.version, "3.0.0");
    }

    #[tokio::test]
    async fn release_not_cached_backend_returns_release() {
        let stores = setup("fb_cur_rls_backend_hit").await;

        let dpl = make_deployed("rls_1");
        stores
            .dpl
            .write("dpl_1".to_string(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let backend_rls = backend_client::Release {
            id: "rls_1".to_string(),
            version: "4.0.0".to_string(),
            git_commit_id: Some("gc_1".to_string()),
            file_rules: Some(vec![]),
            ..Default::default()
        };
        let stub = StubBackend::new().with_release(Ok(backend_rls));

        let result = rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &stub)
            .await
            .unwrap();
        assert_eq!(result.id, "rls_1");
        assert_eq!(result.version, "4.0.0");
        assert_eq!(stub.release_calls(), 1);
    }

    #[tokio::test]
    async fn release_not_cached_backend_404_returns_error() {
        let stores = setup("fb_cur_rls_404").await;

        let dpl = make_deployed("rls_1");
        stores
            .dpl
            .write("dpl_1".to_string(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let err = ServiceErr::HTTPErr(HTTPErr::RequestFailed(RequestFailed {
            request: HttpParams::get("http://test/cache-miss").meta().unwrap(),
            status: reqwest::StatusCode::NOT_FOUND,
            error: None,
            trace: miru_daemon::trace!(),
        }));
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &stub).await;
        assert!(matches!(
            result,
            Err(ServiceErr::HTTPErr(HTTPErr::RequestFailed(_)))
        ));
    }

    #[tokio::test]
    async fn release_not_cached_backend_token_err_returns_error() {
        let stores = setup("fb_cur_rls_token").await;

        let dpl = make_deployed("rls_1");
        stores
            .dpl
            .write("dpl_1".to_string(), dpl, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let err = ServiceErr::SyncErr(SyncErr::AuthnErr(AuthnErr::MockError(AuthnMockError {
            is_network_conn_err: false,
            trace: miru_daemon::trace!(),
        })));
        let stub = StubBackend::new().with_release(Err(err));

        let result = rls_svc::get_current(&stores.dpl, &stores.rls, &stores.rules, &stub).await;
        assert!(matches!(
            result,
            Err(ServiceErr::SyncErr(SyncErr::AuthnErr(_)))
        ));
    }

    fn make_deployed(release_id: &str) -> Deployment {
        Deployment {
            id: "dpl_1".to_string(),
            release_id: release_id.to_string(),
            activity_status: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            target_status: DplTarget::Deployed,
            created_at: DateTime::<Utc>::UNIX_EPOCH,
            ..Default::default()
        }
    }
}
