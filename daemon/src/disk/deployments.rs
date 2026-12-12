// internal crates
use crate::cache;
use crate::models;
use crate::trace;

pub type DplEntry = cache::CacheEntry<models::DeploymentID, models::Deployment>;
pub type Deployments = cache::FileCache<models::DeploymentID, models::Deployment>;

pub fn is_dirty(old: Option<&DplEntry>, new: &models::Deployment) -> bool {
    let old = match old {
        Some(old) => old,
        None => return true,
    };
    old.is_dirty
        || old.value.activity_status != new.activity_status
        || old.value.error_status != new.error_status
        || old.value.deployed_at != new.deployed_at
        || old.value.archived_at != new.archived_at
}

/// Find the currently Deployed deployment, if any.
pub async fn find_deployed(
    deployments: &Deployments,
) -> Result<Option<models::Deployment>, super::DiskErr> {
    let deployed = deployments
        .find_where(|d| d.activity_status == models::DplActivity::Deployed)
        .await?;
    if deployed.len() <= 1 {
        return Ok(deployed.into_iter().next());
    }
    let actual_count = deployed.len();
    let mut targets = deployed
        .into_iter()
        .filter(|d| d.target_status == models::DplTarget::Deployed);
    match (targets.next(), targets.next()) {
        (Some(target), None) => Ok(Some(target)),
        _ => Err(
            cache::CacheErr::FoundTooManyCacheElements(cache::errors::FoundTooManyCacheElements {
                expected_count: 1,
                actual_count,
                filter_name: "deployed".to_string(),
                trace: trace!(),
            })
            .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    // internal crates
    use crate::disk::{self, Layout};
    use crate::models::{Deployment, DplActivity, DplTarget};
    use crate::test_utils::filesys::dirs as test_dirs;

    // =============================== TEST HELPERS ================================= //

    async fn deployments() -> (test_dirs::TempDir, disk::Deployments) {
        let dir = test_dirs::temp("testing").unwrap();
        let layout = Layout::new(dir.to_dir());
        let (deployments, _) = disk::Deployments::spawn(64, layout.deployments(), 1000)
            .await
            .unwrap();
        (dir, deployments)
    }

    // A Deployed deployment is returned by find_deployed.
    #[tokio::test]
    async fn find_deployed_returns_deployed() {
        let (_dir, deployments) = deployments().await;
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

    #[tokio::test]
    async fn find_deployed_prefers_target_during_handoff() {
        let (_dir, deployments) = deployments().await;
        for (id, target_status) in [("old", DplTarget::Archived), ("new", DplTarget::Deployed)] {
            deployments
                .write_if_absent(
                    id.to_string(),
                    Deployment {
                        id: id.to_string(),
                        activity_status: DplActivity::Deployed,
                        target_status,
                        ..Default::default()
                    },
                    |_, _| false,
                )
                .await
                .unwrap();
        }

        let deployed = super::find_deployed(&deployments).await.unwrap();

        assert_eq!(deployed.expect("expected a deployed deployment").id, "new");
    }

    #[tokio::test]
    async fn find_deployed_errors_when_no_deployed_is_targeted() {
        let (_dir, deployments) = deployments().await;
        for id in ["a", "b"] {
            deployments
                .write_if_absent(
                    id.to_string(),
                    Deployment {
                        id: id.to_string(),
                        activity_status: DplActivity::Deployed,
                        target_status: DplTarget::Archived,
                        ..Default::default()
                    },
                    |_, _| false,
                )
                .await
                .unwrap();
        }

        let err = super::find_deployed(&deployments).await.unwrap_err();

        assert!(matches!(
            err,
            crate::disk::DiskErr::CacheErr(crate::cache::CacheErr::FoundTooManyCacheElements(_))
        ));
    }

    // With only a Queued deployment, find_deployed returns None.
    #[tokio::test]
    async fn find_deployed_none_when_only_queued() {
        let (_dir, deployments) = deployments().await;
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
        let (_dir, deployments) = deployments().await;
        deployments.shutdown().await.unwrap();

        let err = super::find_deployed(&deployments).await.unwrap_err();
        assert!(matches!(err, crate::disk::DiskErr::CacheErr(_)));
    }
}
