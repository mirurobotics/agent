// internal crates
use crate::cli;
use crate::crypt::rsa;
use crate::disk::{self, settings};
use crate::filesys::{self, files, Overwrite};
use crate::http;
use crate::models;
use crate::provisioning::{
    errors::*,
    session::{self, Session},
    shared,
};
use crate::telemetry;
use crate::trace;
use crate::version;
use backend_api::models as backend_client;

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, warn};

pub async fn run(layout: &disk::Layout, args: cli::ProvisionArgs) -> i32 {
    let result = provision_in_session(layout, args).await;
    if let Err(err) = &result {
        error!("Provisioning failed: {:?}", err);
    }
    session::report("provision", result)
}

async fn provision_in_session(
    layout: &disk::Layout,
    args: cli::ProvisionArgs,
) -> Result<backend_client::Device, ProvisionErr> {
    let session = Session::start("provision", || determine_settings(&args)).await?;
    let result = provision(
        &session.http_client,
        layout,
        &session.settings,
        &session.token,
        args.device_name,
    )
    .await;
    session.finish().await;
    result
}

pub async fn provision<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    layout: &disk::Layout,
    settings: &settings::Settings,
    token: &str,
    device_name: Option<String>,
) -> Result<backend_client::Device, ProvisionErr> {
    if disk::assert_activated(layout).is_ok() {
        return Err(already_provisioned_err(layout).await);
    }

    let temp_dir = layout.temp_dir();
    let private_key_file = temp_dir.file("private.key");
    let public_key_file = temp_dir.file("public.key");

    let result = async {
        rsa::gen_key_pair(
            rsa::KeySize::Rsa4096,
            &private_key_file,
            &public_key_file,
            Overwrite::Allow,
        )
        .await?;

        let device =
            provision_with_backend(http_client, &public_key_file, token, device_name).await?;
        disk::setup::bootstrap(
            layout,
            &(&device).into(),
            settings,
            &private_key_file,
            &public_key_file,
            version::VERSION,
        )
        .await?;
        Ok(device)
    }
    .await;

    shared::cleanup_temp_files(&[&private_key_file, &public_key_file]).await;
    result
}

async fn already_provisioned_err(layout: &disk::Layout) -> ProvisionErr {
    let device_name = match files::read_json::<models::Device>(&layout.device()).await {
        Ok(device) => device.name,
        Err(err) => {
            error!("unable to read device.json: {err}");
            "unknown".to_string()
        }
    };
    ProvisionErr::AlreadyProvisionedErr(AlreadyProvisionedErr {
        device_name,
        trace: trace!(),
    })
}

async fn provision_with_backend<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    public_key_file: &filesys::File,
    token: &str,
    device_name: Option<String>,
) -> Result<backend_client::Device, ProvisionErr> {
    let public_key_pem = files::read_string(public_key_file).await?;
    let meta = models::system_metadata();
    let payload = backend_client::ProvisionDeviceRequest {
        public_key_pem,
        agent_version: version::VERSION.to_string(),
        os: meta.os,
        hostname: meta.hostname,
        arch: meta.arch,
        os_version: meta.os_version,
        kernel_version: meta.kernel_version,
        name: device_name.unwrap_or_else(telemetry::SystemInfo::host_name),
    };
    let params = http::devices::ProvisionParams {
        payload: &payload,
        token,
    };
    Ok(http::devices::provision(http_client, params).await?)
}

pub fn determine_settings(args: &cli::ProvisionArgs) -> settings::Settings {
    shared::determine_settings(
        args.backend_host.as_deref(),
        args.mqtt_broker_host.as_deref(),
    )
}

#[cfg(test)]
#[path = "provision_tests.rs"]
mod tests;
