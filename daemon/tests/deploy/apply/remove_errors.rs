// internal crates
use super::*;

#[tokio::test]
async fn remove_error_enters_retry() {
    let fixture = Fixture::new().await;

    let cfg_inst = ConfigInstance {
        filepath: "relative/path.json".to_string(),
        ..Default::default()
    };
    fixture.seed_cfg_inst_index_only(&cfg_inst).await;

    fixture
        .seed_for_removal("dpl-remove-err", &[&cfg_inst])
        .await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-remove-err".into(),
            activity: DplActivity::Removing,
            error_status: DplErrStatus::Retrying,
            attempts: 1,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );
    assert!(matches!(
        outcomes[0].error,
        Some(DeployErr::PathNotAllowed(_))
    ));
}

#[tokio::test]
async fn remove_io_error_permission_denied() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("remove-locked/config.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, r#"{"locked": true}"#.into())
        .await;

    fixture.deploy("dpl-remove-locked", &[&cfg_inst]).await;

    let dest = File::new(&cfg_inst.filepath);
    assert!(
        dest.path().exists(),
        "file should exist after initial deploy"
    );

    let parent_dir = dest.parent().unwrap();
    let _read_only = make_read_only(&parent_dir);

    fixture
        .seed_for_removal("dpl-remove-locked", &[&cfg_inst])
        .await;

    let outcomes = fixture.apply().await.unwrap();

    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-remove-locked".into(),
            activity: DplActivity::Removing,
            error_status: DplErrStatus::Retrying,
            attempts: 1,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );

    assert!(
        dest.path().exists(),
        "file should still exist after permission-denied removal"
    );
}
