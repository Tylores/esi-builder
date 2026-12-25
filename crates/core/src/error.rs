use thiserror::Error;

#[derive(Debug, Error)]
pub enum WorkstationError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("owl serialization error: {0}")]
    Owl(String),

    #[error("invalid proposal type: {0}")]
    InvalidProposalType(String),

    #[error("proposal {0} not found")]
    ProposalNotFound(i64),

    #[error("proposal {0} is already '{1}' and cannot be modified")]
    ProposalNotPending(i64, String),

    #[error("invalid proposal payload: {0}")]
    InvalidPayload(String),

    #[error("unresolved CURIE prefix in '{0}'")]
    UnresolvedCurie(String),

    #[error("utf-8 encoding error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
}

pub type Result<T> = std::result::Result<T, WorkstationError>;
