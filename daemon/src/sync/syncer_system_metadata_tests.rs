// internal crates
use crate::sync::syncer::tests::*;
use crate::test_utils::http_client::Call;
use miru_daemon::disk::system_metadata as cache;
use miru_daemon::models;

#[tokio::test]
async fn reported_after_successful_sync() {
    let fixture = Fixture::new("sync_system_metadata_reported").await;

    fixture.syncer.sync().await.unwrap();

    assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
    let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
    assert_eq!(cached, Some(models::system_metadata()));
}

#[tokio::test]
async fn not_reported_again_when_unchanged() {
    let fixture = Fixture::new("sync_system_metadata_unchanged").await;

    fixture.syncer.sync().await.unwrap();
    fixture.reset_cooldown().await;
    fixture.syncer.sync().await.unwrap();

    assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
}

#[tokio::test]
async fn skipped_when_backend_unreachable() {
    let fixture = Fixture::new("sync_system_metadata_unreachable").await;
    fixture
        .http_client
        .set_list_all_deployments(|| Err(network_err()));

    fixture.syncer.sync().await.unwrap_err();

    assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 0);
    let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
    assert_eq!(cached, None);
}

#[tokio::test]
async fn reported_after_non_network_sync_failure() {
    let fixture = Fixture::new("sync_system_metadata_non_network_failure").await;
    fixture
        .http_client
        .set_list_all_deployments(|| Err(app_err()));

    fixture.syncer.sync().await.unwrap_err();

    assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
    let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
    assert_eq!(cached, Some(models::system_metadata()));
}

#[tokio::test]
async fn failure_does_not_fail_sync() {
    let fixture = Fixture::new("sync_system_metadata_failure").await;
    fixture.http_client.set_update_device(|| Err(app_err()));

    fixture.assert_sync_succeeds().await;

    assert_eq!(fixture.http_client.call_count(Call::UpdateDevice), 1);
    let cached = cache::read(&fixture.sys_metadata_cache).await.unwrap();
    assert_eq!(cached, None);
}
