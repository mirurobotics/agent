// internal crates
use super::*;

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
    let (new_file, old_file) = seed_replacement(&fixture, "rls-bad").await;
    assert_rejected(&fixture, &new_file, &old_file).await;
}

#[tokio::test]
async fn duplicate_rule_id_rejects_deployment() {
    let fixture = Fixture::new().await;
    let rule = make_file_rule("fr-1", "/logs/*.log");
    fixture.seed_release("rls-dup", &[rule.clone(), rule]).await;
    let (new_file, old_file) = seed_replacement(&fixture, "rls-dup").await;
    assert_rejected(&fixture, &new_file, &old_file).await;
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
    let (new_file, old_file) = seed_replacement(&fixture, "rls-ok").await;

    let outcomes = fixture.apply().await.unwrap();
    assert!(outcomes.iter().all(|outcome| outcome.error.is_none()));
    assert_eq!(
        outcomes[0].deployment.activity_status,
        DplActivity::Deployed
    );
    assert!(new_file.exists(), "valid release config should be written");
    assert!(!old_file.exists(), "old config should be removed");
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

async fn assert_rejected(fixture: &Fixture, new_file: &File, old_file: &File) {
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
    assert!(!new_file.exists(), "rejected config should not be written");
    assert!(old_file.exists(), "old config should survive the rejection");
}

async fn seed_replacement(fixture: &Fixture, release_id: &str) -> (File, File) {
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

    (File::new(&ci_new.filepath), File::new(&ci_old.filepath))
}
