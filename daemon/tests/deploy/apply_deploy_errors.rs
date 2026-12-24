// internal crates
use super::*;

#[tokio::test]
async fn conflicting_deployments() {
    let fixture = Fixture::new().await;

    let ci1 = make_cfg_inst(fixture.fixture_path("a.json"));
    let ci2 = make_cfg_inst(fixture.fixture_path("b.json"));
    fixture.seed_cfg_inst(&ci1, "{}".into()).await;
    fixture.seed_cfg_inst(&ci2, "{}".into()).await;

    fixture.seed_for_deploy("dpl-1", &[&ci1]).await;
    fixture.seed_for_deploy("dpl-2", &[&ci2]).await;

    match fixture.apply().await {
        Ok(_) => panic!("expected ConflictingDeployments error, got Ok"),
        Err(DeployErr::ConflictingDeployments(err)) => {
            assert_eq!(err.ids.len(), 2);
            assert!(err.ids.contains(&"dpl-1".to_string()));
            assert!(err.ids.contains(&"dpl-2".to_string()));
        }
        Err(other) => panic!("expected ConflictingDeployments, got: {other:?}"),
    }
}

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

#[tokio::test]
async fn invalid_glob_rejects_deployment() {
    let fixture = Fixture::new().await;
    fixture
        .seed_release(
            "rls-bad",
            &[
                make_file_rule("fr-ok", "/logs/*.log"),
                make_file_rule("fr-bad", "/logs/[ab.log"),
            ],
        )
        .await;
    let files = seed_replacement(&fixture, "rls-bad").await;
    assert_rejected(&fixture, &files).await;
}

#[tokio::test]
async fn duplicate_rule_id_rejects_deployment() {
    let fixture = Fixture::new().await;
    let rule = make_file_rule("fr-1", "/logs/*.log");
    fixture.seed_release("rls-dup", &[rule.clone(), rule]).await;
    let files = seed_replacement(&fixture, "rls-dup").await;
    assert_rejected(&fixture, &files).await;
}

#[tokio::test]
async fn missing_release_blocks_deployment() {
    let fixture = Fixture::new().await;
    let cfg_inst = make_cfg_inst(fixture.fixture_path("config.json"));
    fixture.seed_cfg_inst(&cfg_inst, r#"{"a": 1}"#.into()).await;
    let dpl = make_deployment(
        "dpl-1",
        DplTarget::Deployed,
        DplActivity::Queued,
        vec![cfg_inst.id.clone()],
    );
    fixture
        .deployments
        .write(dpl.id.clone(), dpl, |_, _| false, Overwrite::Allow)
        .await
        .unwrap();

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].deployment.error_status, DplErrStatus::Retrying);
    assert!(matches!(outcomes[0].error, Some(DeployErr::DiskErr(_))));
    assert!(!File::new(&cfg_inst.filepath).exists());
}

#[tokio::test]
async fn valid_rules_deploy() {
    let fixture = Fixture::new().await;
    fixture
        .seed_release("rls-ok", &[make_file_rule("fr-ok", "/logs/**/*.log")])
        .await;
    let files = seed_replacement(&fixture, "rls-ok").await;

    let outcomes = fixture.apply().await.unwrap();
    assert!(outcomes.iter().all(|outcome| outcome.error.is_none()));
    assert_eq!(
        outcomes[0].deployment.activity_status,
        DplActivity::Deployed
    );
    assert!(
        files.new_file.exists(),
        "valid release config should be written"
    );
    assert!(!files.old_file.exists(), "old config should be removed");
}

fn make_file_rule(id: &str, glob: &str) -> FileRule {
    FileRule {
        id: id.to_string(),
        source: FileRuleSource {
            glob: glob.to_string(),
            stability_window_secs: 0,
        },
        ..Default::default()
    }
}

async fn assert_rejected(fixture: &Fixture, files: &Replacement) {
    let outcomes = fixture.apply().await.unwrap();

    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-new".into(),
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
        Some(DeployErr::InvalidFileRules(_))
    ));
    assert!(
        !files.new_file.exists(),
        "rejected config should not be written"
    );
    assert!(
        files.old_file.exists(),
        "old config should survive the rejection"
    );
}

struct Replacement {
    new_file: File,
    old_file: File,
}

async fn seed_replacement(fixture: &Fixture, release_id: &str) -> Replacement {
    let ci_old = make_cfg_inst(fixture.fixture_path("old-config.json"));
    fixture
        .seed_cfg_inst(&ci_old, r#"{"old": true}"#.into())
        .await;
    fixture.seed_for_deploy("dpl-old", &[&ci_old]).await;
    fixture.apply().await.unwrap();
    fixture.seed_for_removal("dpl-old", &[&ci_old]).await;

    let ci_new = make_cfg_inst(fixture.fixture_path("new-config.json"));
    fixture
        .seed_cfg_inst(&ci_new, r#"{"new": true}"#.into())
        .await;
    let mut dpl = make_deployment(
        "dpl-new",
        DplTarget::Deployed,
        DplActivity::Queued,
        vec![ci_new.id.clone()],
    );
    dpl.release_id = release_id.to_string();
    fixture.seed_deployment(&dpl).await;

    Replacement {
        new_file: File::new(&ci_new.filepath),
        old_file: File::new(&ci_old.filepath),
    }
}
