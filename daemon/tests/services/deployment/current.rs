// internal crates
use crate::services::deployment::service_fixture::{make_deployment, setup, Fixture};
use miru_daemon::filesys::Overwrite;
use miru_daemon::models::DplActivity;
use miru_daemon::services::deployment as dpl_svc;
use miru_daemon::services::ServiceErr;

pub mod get_current_deployment {
    use super::*;

    #[tokio::test]
    async fn returns_deployed_deployment() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("get_cur_dpl").await;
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

        let result = dpl_svc::get_current(&dpl_stor).await.unwrap();
        assert_eq!(result.id, "dpl_1");
        assert_eq!(result.activity_status, DplActivity::Deployed);
    }

    #[tokio::test]
    async fn skips_non_deployed() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("get_cur_dpl_skip").await;
        let queued = make_deployment("dpl_q", DplActivity::Queued);
        dpl_stor
            .write("dpl_q".to_string(), queued, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
        let deployed = make_deployment("dpl_d", DplActivity::Deployed);
        dpl_stor
            .write(
                "dpl_d".to_string(),
                deployed,
                |_, _| false,
                Overwrite::Allow,
            )
            .await
            .unwrap();

        let result = dpl_svc::get_current(&dpl_stor).await.unwrap();
        assert_eq!(result.id, "dpl_d");
    }

    #[tokio::test]
    async fn no_deployed_returns_error() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("get_cur_dpl_none").await;
        let queued = make_deployment("dpl_q", DplActivity::Queued);
        dpl_stor
            .write("dpl_q".to_string(), queued, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result = dpl_svc::get_current(&dpl_stor).await;
        assert!(matches!(result, Err(ServiceErr::CacheErr(_))));
    }

    #[tokio::test]
    async fn empty_cache_returns_error() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("get_cur_dpl_empty").await;

        let result = dpl_svc::get_current(&dpl_stor).await;
        assert!(matches!(result, Err(ServiceErr::CacheErr(_))));
    }

    #[tokio::test]
    async fn multiple_deployed_returns_error() {
        let Fixture {
            dir: _dir,
            dpl_stor,
        } = setup("get_cur_dpl_multi").await;
        let dpl_a = make_deployment("dpl_a", DplActivity::Deployed);
        dpl_stor
            .write("dpl_a".to_string(), dpl_a, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();
        let dpl_b = make_deployment("dpl_b", DplActivity::Deployed);
        dpl_stor
            .write("dpl_b".to_string(), dpl_b, |_, _| false, Overwrite::Allow)
            .await
            .unwrap();

        let result = dpl_svc::get_current(&dpl_stor).await;
        assert!(matches!(result, Err(ServiceErr::CacheErr(_))));
    }
}
