// internal crates
use crate::cli;
use crate::crypt::rsa;
use crate::disk::{self, settings};
use crate::filesys::{self, dirs, files, Overwrite};
use crate::http;
use crate::models;
use crate::provisioning::{
    errors::*,
    session::{self, Session},
    shared,
};
use crate::version;
use backend_api::models as backend_client;

// external crates
#[allow(unused_imports)]
use tracing::{debug, error, info, warn};

pub async fn run(layout: &disk::Layout, args: cli::ReprovisionArgs) -> i32 {
    let result = reprovision_in_session(layout, args).await;
    if let Err(err) = &result {
        error!("Reprovisioning failed: {:?}", err);
    }
    session::report("reprovision", result)
}

async fn reprovision_in_session(
    layout: &disk::Layout,
    args: cli::ReprovisionArgs,
) -> Result<backend_client::Device, ProvisionErr> {
    let session = Session::start("reprovision", || determine_settings(&args)).await?;
    let result = reprovision(
        &session.http_client,
        layout,
        &session.settings,
        &session.token,
    )
    .await;
    session.finish().await;
    result
}

pub async fn reprovision<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    layout: &disk::Layout,
    settings: &settings::Settings,
    token: &str,
) -> Result<backend_client::Device, ProvisionErr> {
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

        let device = reprovision_with_backend(http_client, &public_key_file, token).await?;
        disk::setup::bootstrap(
            layout,
            &(&device).into(),
            settings,
            &private_key_file,
            &public_key_file,
            version::VERSION,
        )
        .await?;
        dirs::delete(&layout.calibrations().root).await?;
        Ok(device)
    }
    .await;

    shared::cleanup_temp_files(&[&private_key_file, &public_key_file]).await;
    result
}

async fn reprovision_with_backend<HTTPClientT: http::ClientI>(
    http_client: &HTTPClientT,
    public_key_file: &filesys::File,
    token: &str,
) -> Result<backend_client::Device, ProvisionErr> {
    let public_key_pem = files::read_string(public_key_file).await?;
    let meta = models::system_metadata();
    let payload = backend_client::ReprovisionDeviceRequest {
        public_key_pem,
        agent_version: version::VERSION.to_string(),
        os: meta.os,
        hostname: meta.hostname,
        arch: meta.arch,
        os_version: meta.os_version,
        kernel_version: meta.kernel_version,
    };
    let params = http::devices::ReprovisionParams {
        payload: &payload,
        token,
    };
    Ok(http::devices::reprovision(http_client, params).await?)
}

pub fn determine_settings(args: &cli::ReprovisionArgs) -> settings::Settings {
    shared::determine_settings(
        args.backend_host.as_deref(),
        args.mqtt_broker_host.as_deref(),
    )
}

#[cfg(test)]
#[path = "reprovision_tests.rs"]
mod tests;
