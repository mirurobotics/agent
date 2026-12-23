// internal crates
use crate::authn;
use crate::disk::{self, errors::*, layout::Layout, settings::Settings};
use crate::filesys::{self, dirs, files, Overwrite, WriteOptions};
use crate::models;

/// Resets any existing storage state.
pub async fn bootstrap(
    layout: &Layout,
    device: &models::Device,
    settings: &Settings,
    private_key_file: &filesys::File,
    public_key_file: &filesys::File,
    version: &str,
) -> Result<(), DiskErr> {
    let auth_dir = layout.auth();
    dirs::create_if_absent(&auth_dir.root).await?;

    files::move_to(private_key_file, &auth_dir.private_key(), Overwrite::Allow).await?;
    files::move_to(public_key_file, &auth_dir.public_key(), Overwrite::Allow).await?;

    reset(layout, device, settings, version).await
}

/// Keeps the RSA keypair under `auth/`: it is the device's identity at the control plane.
pub async fn reset(
    layout: &Layout,
    device: &models::Device,
    settings: &Settings,
    agent_version: &str,
) -> Result<(), DiskErr> {
    let auth_dir = layout.auth();
    dirs::create_if_absent(&auth_dir.root).await?;

    let device_file = layout.device();
    files::write_json(&device_file, &device, WriteOptions::OVERWRITE_ATOMIC).await?;

    let settings_file = layout.settings();
    files::write_json(&settings_file, &settings, WriteOptions::OVERWRITE_ATOMIC).await?;

    let token = authn::Token::default();
    files::write_json(&auth_dir.token(), &token, WriteOptions::OVERWRITE_ATOMIC).await?;

    dirs::delete(&layout.resources()).await?;

    let events_dir = layout.events_dir();
    dirs::delete(&events_dir).await?;
    dirs::create_if_absent(&events_dir).await?;

    // lint:allow(funccomment) — written last, so the marker means a complete bootstrap
    disk::agent_version::write(&layout.agent_version(), agent_version).await?;

    Ok(())
}
