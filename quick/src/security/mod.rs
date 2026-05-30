use std::sync::Arc;

use crate::error::Result;

pub trait TokenVerifier: Send + Sync {
    fn verify(&self, token: &str) -> Result<()>;
}

pub trait RcHashVerifier: Send + Sync {
    fn verify(&self, expected: &str, actual: &str) -> Result<()>;
}

pub struct QuickSecurity<T: TokenVerifier, R: RcHashVerifier> {
    token_verifier: Arc<T>,
    rc_hash_verifier: Arc<R>,
}

impl<T: TokenVerifier, R: RcHashVerifier> QuickSecurity<T, R> {
    pub fn new(token_verifier: Arc<T>, rc_hash_verifier: Arc<R>) -> Self {
        Self {
            token_verifier,
            rc_hash_verifier,
        }
    }

    pub fn verify(
        &self,
        token: Option<&str>,
        expected_rc_hash: Option<&str>,
        actual_rc_hash: Option<&str>,
    ) -> Result<()> {
        if let Some(token) = token {
            self.token_verifier.verify(token)?;
        }

        if let (Some(expected), Some(actual)) = (expected_rc_hash, actual_rc_hash) {
            self.rc_hash_verifier.verify(expected, actual)?;
        }

        Ok(())
    }
}

pub struct NoopTokenVerifier;

impl TokenVerifier for NoopTokenVerifier {
    fn verify(&self, _token: &str) -> Result<()> {
        Ok(())
    }
}

pub struct NoopRcHashVerifier;

impl RcHashVerifier for NoopRcHashVerifier {
    fn verify(&self, _expected: &str, _actual: &str) -> Result<()> {
        Ok(())
    }
}
