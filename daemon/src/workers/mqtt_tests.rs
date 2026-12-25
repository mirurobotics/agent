// internal crates
use crate::test_utils::{
    filesys::dirs as test_dirs, mqtt as test_mqtt, syncer::MockSyncer,
    token_manager::MockTokenManager,
};
use crate::workers::mqtt::*;

// external crates
use rumqttc::Incoming;

#[tokio::test]
async fn a_good_event_resets_the_error_streak() {
    let dir = test_dirs::temp("mqtt_streak").unwrap();
    let layout = disk::Layout::new(dir.to_dir());
    let device = models::Device::default();
    let device_stor = disk::Device::spawn_with_default(64, layout.device(), device.clone())
        .await
        .unwrap()
        .handle;
    let connection = mqtt::Connection::new(&test_mqtt::options());
    let state = State {
        connection,
        err_streak: 3,
    };

    let state = handle_poll_result(
        state,
        Ok(Event::Incoming(Incoming::PingResp)),
        &device,
        &MockTokenManager::new(authn::Token::default()),
        &MockSyncer::default(),
        &Options::default(),
        &device_stor,
    )
    .await;

    assert_eq!(state.err_streak, 0);
}
