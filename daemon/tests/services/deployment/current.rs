// internal crates
use crate::test_utils::filesys::dirs as test_dirs;
use miru_daemon::cache::CacheErr;
use miru_daemon::disk::{Deployments, DiskErr};
use miru_daemon::filesys::Overwrite;
use miru_daemon::models::{Deployment, DplActivity, DplErrStatus, DplTarget};
use miru_daemon::services::deployment as dpl_svc;
use miru_daemon::services::ServiceErr;

// external crates
use chrono::{DateTime, Utc};

async fn setup(name: &str) -> (test_dirs::TempDir, Deployments) {
    let dir = test_dirs::temp(name).unwrap();
    let (dpl_stor, _) = Deployments::spawn(16, dir.file("deployments.json"), 1000)
        .await
        .unwrap();
    (dir, dpl_stor)
}

fn make_deployment(id: &str, activity: DplActivity) -> Deployment {
    Deployment {
        id: id.to_string(),
        activity_status: activity,
        error_status: DplErrStatus::None,
        target_status: DplTarget::Deployed,
        created_at: DateTime::<Utc>::UNIX_EPOCH,
        ..Default::default()
    }
}

pub mod get_current_deployment {
    use super::*;

    #[tokio::test]
    async fn returns_deployed_deployment() {
        let (_dir, stor) = setup("get_cur_dpl").await;
        let dpl = make_deployment("dpl_1", DplActivity::Deployed);
        stor.write(
            "dpl_1".to_string(),
            dpl.clone(),
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

        let result = dpl_svc::get_current(&stor).await.unwrap();
        assert_eq!(result.id, "dpl_1");
        assert_eq!(result.activity_status, DplActivity::Deployed);
    }

    #[tokio::test]
    async fn skips_non_deployed() {
        let (_dir, stor) = setup("get_cur_dpl_skip").await;
        let queued = make_deployment("dpl_q", DplActivity::Queued);
        stor.write("dpl_q".to_string(), queued, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
        let deployed = make_deployment("dpl_d", DplActivity::Deployed);
        stor.write(
            "dpl_d".to_string(),
            deployed,
            |_, _| false,
            Overwrite::Allow,
        )
        .await
        .unwrap();

        let result = dpl_svc::get_current(&stor).await.unwrap();
        assert_eq!(result.id, "dpl_d");
    }

    #[tokio::test]
    async fn no_deployed_returns_error() {
        let (_dir, stor) = setup("get_cur_dpl_none").await;
        let queued = make_deployment("dpl_q", DplActivity::Queued);
        stor.write("dpl_q".to_string(), queued, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result = dpl_svc::get_current(&stor).await;
        assert!(matches!(
            result,
            Err(ServiceErr::CurrentDeploymentNotFoundErr(_))
        ));
    }

    #[tokio::test]
    async fn empty_cache_returns_error() {
        let (_dir, stor) = setup("get_cur_dpl_empty").await;

        let result = dpl_svc::get_current(&stor).await;
        assert!(matches!(
            result,
            Err(ServiceErr::CurrentDeploymentNotFoundErr(_))
        ));
    }

    #[tokio::test]
    async fn multiple_deployed_returns_error() {
        let (_dir, stor) = setup("get_cur_dpl_multi").await;
        let dpl_a = make_deployment("dpl_a", DplActivity::Deployed);
        stor.write("dpl_a".to_string(), dpl_a, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
        let dpl_b = make_deployment("dpl_b", DplActivity::Deployed);
        stor.write("dpl_b".to_string(), dpl_b, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result = dpl_svc::get_current(&stor).await;
        assert!(matches!(
            result,
            Err(ServiceErr::DiskErr(DiskErr::CacheErr(
                CacheErr::FoundTooManyCacheElements(_)
            )))
        ));
    }

    #[tokio::test]
    async fn prefers_target_during_handoff() {
        let (_dir, stor) = setup("get_cur_dpl_handoff").await;
        let old = Deployment {
            target_status: DplTarget::Archived,
            ..make_deployment("dpl_old", DplActivity::Deployed)
        };
        stor.write("dpl_old".to_string(), old, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
        let new = make_deployment("dpl_new", DplActivity::Deployed);
        stor.write("dpl_new".to_string(), new, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result = dpl_svc::get_current(&stor).await.unwrap();
        assert_eq!(result.id, "dpl_new");
    }
}
