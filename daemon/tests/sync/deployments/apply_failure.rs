// internal crates
use super::*;
use miru_daemon::deploy::errors::DeployErr;

#[tokio::test]
async fn conflicting_deployments() {
    let fixture = Fixture::new("apply_conflicting").await;
    let dpl_1 = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    let dpl_2 = make_deployment("dpl_2", cfg_inst_args(&fixture, &["cfg_inst_2"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![dpl_1.clone(), dpl_2.clone()]));

    let err = fixture.sync().await.unwrap_err();
    let has_conflict = matches!(
        &err,
        SyncErr::SyncErrors(sync_errs) if sync_errs.errors.iter().any(|err|
            matches!(err, SyncErr::DeployErr(deploy_err) if matches!(deploy_err.as_ref(), DeployErr::ConflictingDeployments(_)))
        )
    );
    assert!(
        has_conflict,
        "expected ConflictingDeployments error, got: {err:?}"
    );
}

#[tokio::test]
async fn content_missing_triggers_retrying() {
    let fixture = Fixture::new("apply_content_missing").await;
    let backend_dep = make_deployment("dpl_1", cfg_inst_args(&fixture, &["cfg_inst_1"]));
    fixture
        .http_client
        .set_list_all_deployments(move || Ok(vec![backend_dep.clone()]));
    fixture
        .http_client
        .set_get_cfg_inst_content(|_id| Err(app_err()));

    fixture.sync().await.unwrap_err();

    let cached = read_deployment(&fixture.deployment_stor, "dpl_1").await;
    assert_eq!(
        cached.error_status,
        DplErrStatus::Retrying,
        "FSM should transition to Retrying on deploy error"
    );
    assert!(cached.attempts > 0, "attempts should be bumped");
    assert!(
        cached.cooldown_ends_at > DateTime::<Utc>::UNIX_EPOCH,
        "cooldown should be set"
    );
}
