// internal crates
use super::*;

#[tokio::test]
async fn empty_config_instances() {
    let fixture = Fixture::new().await;

    fixture.seed_for_deploy("dpl-empty", &[]).await;

    fixture.seed_for_removal("dpl-to-remove", &[]).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-empty".into(),
            activity: DplActivity::Queued,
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
        Some(DeployErr::EmptyConfigInstances(_))
    ));
}

#[tokio::test]
async fn missing_config_instance_index_entry() {
    let fixture = Fixture::new().await;

    let dpl = make_deployment(
        "dpl-missing-index-entry",
        DplTarget::Deployed,
        DplActivity::Queued,
        vec!["non-existent-ci-id".to_string()],
    );
    fixture.seed_deployment(&dpl).await;

    fixture.seed_for_removal("dpl-to-remove", &[]).await;

    let result = fixture.apply().await;
    assert!(
        matches!(result, Err(DeployErr::CacheErr(_))),
        "read_cfg_insts should fail before any deployment is attempted"
    );
}

#[tokio::test]
async fn missing_content() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("test/filepath.json"));
    fixture.seed_cfg_inst_index_only(&cfg_inst).await;

    fixture
        .seed_for_deploy("dpl-no-content", &[&cfg_inst])
        .await;

    fixture.seed_for_removal("dpl-to-remove", &[]).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-no-content".into(),
            activity: DplActivity::Queued,
            error_status: DplErrStatus::Retrying,
            attempts: 1,
            has_error: true,
            has_wait: true,
            in_cooldown: true,
            transitioned: true,
        }
    );
    assert!(matches!(outcomes[0].error, Some(DeployErr::CacheErr(_))));
}

#[tokio::test]
async fn config_instance_write_permission_denied() {
    let fixture = Fixture::new().await;

    let locked_dir = fixture.temp_dir.subdir("locked");
    dirs::create(&locked_dir).await.unwrap();
    let _read_only = make_read_only(&locked_dir);

    let cfg_inst = make_cfg_inst(locked_dir.file("config.json").path().display().to_string());
    fixture
        .seed_cfg_inst(&cfg_inst, r#"{"locked": true}"#.into())
        .await;

    fixture
        .seed_for_deploy("dpl-inaccessible-dest", &[&cfg_inst])
        .await;

    fixture.seed_for_removal("dpl-to-remove", &[]).await;

    let outcomes = fixture.apply().await.unwrap();

    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-inaccessible-dest".into(),
            activity: DplActivity::Queued,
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
        Some(DeployErr::WriteAccessDenied(_))
    ));
}
