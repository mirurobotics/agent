// standard crates
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

// internal crates
use crate::authn::TokenManagerExt;
use crate::cooldown;
use crate::errors::*;

// external crates
use chrono::Utc;
use tracing::{debug, error, info};

#[derive(Debug, Clone)]
pub struct TokenRefreshWorkerOptions {
    pub refresh_advance_secs: i64,
    pub backoff: cooldown::Backoff,
}

impl Default for TokenRefreshWorkerOptions {
    fn default() -> Self {
        Self {
            refresh_advance_secs: 60 * 15,
            backoff: cooldown::Backoff {
                base_secs: 12,
                growth_factor: 2,
                max_secs: 60 * 60,
            },
        }
    }
}

pub async fn run_token_refresh_worker<F, Fut, TokenManagerT: TokenManagerExt>(
    options: &TokenRefreshWorkerOptions,
    token_mngr: &TokenManagerT,
    sleep_fn: F, // for testing purposes
    mut shutdown_signal: Pin<Box<impl Future<Output = ()> + Send + 'static>>,
) where
    F: Fn(Duration) -> Fut,
    Fut: Future<Output = ()> + Send,
{
    info!("Running token refresh worker");
    let mut err_streak = 0;

    loop {
        let next_wait = refresh_once(options, token_mngr, &mut err_streak).await;

        let refresh_time = Utc::now() + next_wait;
        debug!("waiting until {:?} to refresh token", refresh_time);

        tokio::select! {
            _ = shutdown_signal.as_mut() => {
                info!("token refresh worker shutdown complete");
                return;
            }
            _ = sleep_fn(next_wait) => {},
        }
    }
}

async fn refresh_once<TokenManagerT: TokenManagerExt>(
    options: &TokenRefreshWorkerOptions,
    token_mngr: &TokenManagerT,
    err_streak: &mut u32,
) -> Duration {
    let wait_err_streak = match token_mngr.refresh_token().await {
        Ok(_) => {
            log_refresh_success(*err_streak);
            *err_streak = 0;
            0
        }
        Err(err) if err.is_network_conn_err() => {
            debug!("unable to refresh token due to a network connection error: {err:?}");
            // lint:allow(funccomment) — network errors are expected: retry at the base cooldown
            0
        }
        Err(err) => {
            error!(
                "error refreshing token (error streak: {}): {err:?}",
                *err_streak
            );
            *err_streak += 1;
            *err_streak
        }
    };
    calc_refresh_wait(
        token_mngr,
        options.refresh_advance_secs,
        wait_err_streak,
        options.backoff,
    )
    .await
}

fn log_refresh_success(err_streak: u32) {
    if err_streak > 0 {
        info!("token refreshed successfully after an error streak of {err_streak} errors");
    } else {
        info!("token refreshed successfully");
    }
}

pub async fn calc_refresh_wait<TokenManagerT: TokenManagerExt>(
    token_mngr: &TokenManagerT,
    refresh_advance_secs: i64,
    err_streak: u32,
    backoff: cooldown::Backoff,
) -> Duration {
    let cooldown_secs = cooldown::calc(&backoff, err_streak);

    match token_mngr.get_token().await {
        Ok(token) => {
            let expiration = token.expires_at;
            let secs_until_exp = (expiration - Utc::now()).num_seconds();

            if secs_until_exp < refresh_advance_secs {
                Duration::from_secs(cooldown_secs as u64)
            } else {
                Duration::from_secs((secs_until_exp - refresh_advance_secs) as u64)
            }
        }
        Err(err) => {
            error!("Error fetching token from token manager: {:#?}", err);
            Duration::from_secs(cooldown_secs as u64)
        }
    }
}
