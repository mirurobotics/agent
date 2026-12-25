// internal crates
use crate::disk::{self, Layout};
use crate::models::{Deployment, DplActivity};
use crate::test_utils::filesys::dirs as test_dirs;

struct Fixture {
    _dir: test_dirs::TempDir,
    deployments: disk::Deployments,
}

// A Deployed deployment is returned by find_deployed.
#[tokio::test]
async fn find_deployed_returns_deployed() {
    let Fixture { _dir, deployments } = deployments().await;
    deployments
        .write_if_absent(
            "dpl".to_string(),
            Deployment {
                id: "dpl".to_string(),
                activity_status: DplActivity::Deployed,
                release_id: "rel".to_string(),
                ..Default::default()
            },
            |_, _| false,
        )
        .await
        .unwrap();

    let deployed = super::find_deployed(&deployments).await.unwrap();
    let deployed = deployed.expect("expected a deployed deployment");
    assert_eq!(deployed.id, "dpl");
    assert_eq!(deployed.release_id, "rel");
}

// With only a Queued deployment, find_deployed returns None.
#[tokio::test]
async fn find_deployed_none_when_only_queued() {
    let Fixture { _dir, deployments } = deployments().await;
    deployments
        .write_if_absent(
            "dpl".to_string(),
            Deployment {
                id: "dpl".to_string(),
                activity_status: DplActivity::Queued,
                release_id: "rel".to_string(),
                ..Default::default()
            },
            |_, _| false,
        )
        .await
        .unwrap();

    assert!(super::find_deployed(&deployments).await.unwrap().is_none());
}

// A shut-down deployments store makes find_deployed return an error (it is NOT
// swallowed to None as the old union-based traversal assumed).
#[tokio::test]
async fn find_deployed_errors_when_store_shut_down() {
    let Fixture { _dir, deployments } = deployments().await;
    deployments.shutdown().await.unwrap();

    let err = super::find_deployed(&deployments).await.unwrap_err();
    assert!(matches!(err, crate::disk::DiskErr::CacheErr(_)));
}

// =============================== TEST HELPERS ================================= //
async fn deployments() -> Fixture {
    let dir = test_dirs::temp("testing").unwrap();
    let layout = Layout::new(dir.to_dir());
    let deployments = disk::Deployments::spawn(64, layout.deployments(), 1000)
        .await
        .unwrap()
        .handle;
    Fixture {
        _dir: dir,
        deployments,
    }
}
