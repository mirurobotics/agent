// internal crates
use super::*;

#[tokio::test]
async fn archived_target_deployed_activity() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("remove-me.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, r#"{"old": true}"#.into())
        .await;

    fixture.deploy("dpl-deploy-first", &[&cfg_inst]).await;

    fixture
        .seed_for_removal("dpl-deploy-first", &[&cfg_inst])
        .await;

    let dest = File::new(&cfg_inst.filepath);
    assert!(dest.path().exists(), "file should exist before removal");

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-deploy-first".into(),
            activity: DplActivity::Archived,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );
    assert!(
        !dest.path().exists(),
        "file should be deleted after removal"
    );
}

#[tokio::test]
async fn staged_target_deployed_activity() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("staged-remove.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, r#"{"staged": true}"#.into())
        .await;

    fixture.deploy("dpl-staged-remove", &[&cfg_inst]).await;

    let dest = File::new(&cfg_inst.filepath);
    assert!(
        dest.path().exists(),
        "file should exist after initial deploy"
    );

    let dpl = make_deployment(
        "dpl-staged-remove",
        DplTarget::Staged,
        DplActivity::Deployed,
        vec![cfg_inst.id.clone()],
    );
    fixture.seed_deployment(&dpl).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-staged-remove".into(),
            activity: DplActivity::Archived,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );
    assert!(
        !dest.path().exists(),
        "file should be deleted after staged removal"
    );
}

#[tokio::test]
async fn empty_config_instances_is_noop() {
    let fixture = Fixture::new().await;

    fixture.seed_for_removal("dpl-empty", &[]).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-empty".into(),
            activity: DplActivity::Archived,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );
}

#[tokio::test]
async fn dont_remove_protects_shared_files() {
    let fixture = Fixture::new().await;

    let ci_shared = make_cfg_inst(fixture.fixture_path("shared.json"));
    fixture
        .seed_cfg_inst(&ci_shared, r#"{"shared": true}"#.into())
        .await;
    let ci_old = make_cfg_inst(fixture.fixture_path("old-only.json"));
    fixture.seed_cfg_inst(&ci_old, "{}".into()).await;

    fixture.deploy("dpl-old", &[&ci_shared, &ci_old]).await;

    fixture.seed_for_deploy("dpl-new", &[&ci_shared]).await;
    fixture
        .seed_for_removal("dpl-old", &[&ci_shared, &ci_old])
        .await;

    let shared_dest = File::new(&ci_shared.filepath);
    let old_dest = File::new(&ci_old.filepath);

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 2);

    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-new".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );

    assert_eq!(
        ComparableOutcome::from(&outcomes[1]),
        ComparableOutcome {
            id: "dpl-old".into(),
            activity: DplActivity::Archived,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );

    assert!(
        shared_dest.path().exists(),
        "shared file should be protected from deletion"
    );
    assert!(!old_dest.path().exists(), "old-only file should be deleted");
}

#[tokio::test]
async fn already_removing_transitions_to_archived() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("removing.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, r#"{"removing": true}"#.into())
        .await;

    fixture.deploy("dpl-removing", &[&cfg_inst]).await;

    let dpl = Deployment {
        id: "dpl-removing".to_string(),
        target_status: DplTarget::Archived,
        activity_status: DplActivity::Removing,
        config_instance_ids: vec![cfg_inst.id.clone()],
        ..Default::default()
    };
    fixture.seed_deployment(&dpl).await;

    let dest = File::new(&cfg_inst.filepath);
    assert!(dest.path().exists(), "file should exist before removal");

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-removing".into(),
            activity: DplActivity::Archived,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );
    assert!(
        !dest.path().exists(),
        "file should be deleted after removal"
    );
}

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
