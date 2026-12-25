// internal crates
use crate::models::device::*;

#[test]
fn from_openapi_device_maps_fields() {
    let api_device = backend_api::models::Device {
        id: "dev-123".to_string(),
        name: "my-robot".to_string(),
        session_id: "sess-456".to_string(),
        ..Default::default()
    };

    let device: Device = (&api_device).into();

    assert_eq!(
        device,
        Device {
            id: "dev-123".to_string(),
            name: "my-robot".to_string(),
            session_id: "sess-456".to_string(),
            activated: true,
            status: DeviceStatus::Online,
            last_synced_at: DateTime::<Utc>::UNIX_EPOCH,
            last_connected_at: DateTime::<Utc>::UNIX_EPOCH,
            last_disconnected_at: DateTime::<Utc>::UNIX_EPOCH,
        }
    );
}
