// standard crates
use std::sync::{Arc, Mutex};

// internal crates
use miru_daemon::authn::{AuthnErr, Token, TokenManagerExt};

// external crates
use chrono::Utc;

/// Panics on a second `get_token`; use `MockTokenManager` when the flow fetches twice.
pub struct StubTokenManager {
    response: Mutex<Option<Result<Arc<Token>, AuthnErr>>>,
}

impl StubTokenManager {
    pub fn ok(token: &str) -> Self {
        let token = Token {
            token: token.to_string(),
            expires_at: Utc::now() + chrono::Duration::hours(1),
        };
        Self {
            response: Mutex::new(Some(Ok(Arc::new(token)))),
        }
    }
    pub fn err(err: AuthnErr) -> Self {
        Self {
            response: Mutex::new(Some(Err(err))),
        }
    }
}

impl TokenManagerExt for StubTokenManager {
    async fn shutdown(&self) -> Result<(), AuthnErr> {
        Ok(())
    }

    async fn get_token(&self) -> Result<Arc<Token>, AuthnErr> {
        self.response
            .lock()
            .unwrap()
            .take()
            .expect("StubTokenManager: no canned token response")
    }

    async fn refresh_token(&self) -> Result<(), AuthnErr> {
        Ok(())
    }
}
