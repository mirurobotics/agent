// internal crates
use super::*;

#[tokio::test]
async fn deployed_target_first_then_actionables() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("active.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, "active-content".into())
        .await;

    fixture.seed_for_deploy("dpl-active", &[&cfg_inst]).await;
    fixture.seed_for_removal("dpl-stale", &[]).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 2);
    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "dpl-active".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        },
        "the deployed target should come first"
    );
    assert_eq!(
        ComparableOutcome::from(&outcomes[1]),
        ComparableOutcome {
            id: "dpl-stale".into(),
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
async fn stale_removed_alongside_active() {
    let fixture = Fixture::new().await;

    let cfg_inst = make_cfg_inst(fixture.fixture_path("active.json"));
    fixture
        .seed_cfg_inst(&cfg_inst, "active-content".into())
        .await;

    fixture.seed_for_deploy("active", &[&cfg_inst]).await;
    fixture.seed_for_removal("stale-1", &[]).await;
    fixture.seed_for_removal("stale-2", &[]).await;

    let outcomes = fixture.apply().await.unwrap();
    assert_eq!(outcomes.len(), 3);

    assert_eq!(
        ComparableOutcome::from(&outcomes[0]),
        ComparableOutcome {
            id: "active".into(),
            activity: DplActivity::Deployed,
            error_status: DplErrStatus::None,
            attempts: 0,
            has_error: false,
            has_wait: false,
            in_cooldown: false,
            transitioned: true,
        }
    );

    let stale_expected = ComparableOutcome {
        id: String::new(),
        activity: DplActivity::Archived,
        error_status: DplErrStatus::None,
        attempts: 0,
        has_error: false,
        has_wait: false,
        in_cooldown: false,
        transitioned: true,
    };
    let stale_outcomes: Vec<_> = outcomes
        .iter()
        .filter(|outcome| outcome.deployment.id.starts_with("stale"))
        .collect();
    assert_eq!(stale_outcomes.len(), 2);
    for outcome in stale_outcomes {
        let mut actual = ComparableOutcome::from(outcome);
        actual.id = String::new();
        assert_eq!(actual, stale_expected);
    }
}
