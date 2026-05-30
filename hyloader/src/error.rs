use thiserror::Error;

use crate::types::ArtifactKind;

pub type Result<T> = core::result::Result<T, HyloaderError>;

#[derive(Debug, Error)]
pub enum HyloaderError {
    #[error("missing entry handler for kind {entry_kind:?}")]
    MissingEntryHandler { entry_kind: ArtifactKind },

    #[error("unable to resolve root artifact for kind {entry_kind:?} with context '{context}'")]
    MissingRoot {
        entry_kind: ArtifactKind,
        context: String,
    },

    #[error("invalid dependency graph: {0}")]
    InvalidGraph(String),

    #[error("artifact '{0}' not found in dependency graph")]
    ArtifactMissing(String),

    #[error("resolution error: {0}")]
    Resolution(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("runtime error: {0}")]
    Runtime(String),

    #[error("link error: {0}")]
    Link(String),

    #[error("bridge error: {0}")]
    Bridge(String),

    #[error("state lock poisoned: {0}")]
    LockPoisoned(&'static str),
}
