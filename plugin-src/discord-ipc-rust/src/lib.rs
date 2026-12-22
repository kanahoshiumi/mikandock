mod ipc;
mod ipc_socket;
mod utils;

pub mod models;

pub use ipc::DiscordIpcClient;

#[derive(thiserror::Error, Debug)]
pub enum DiscordRPCError {
    #[error("Could not find the IPC pipe")]
    PipeNotFound,
    #[error("Could not connect to Discord")]
    CouldNotConnect,
    #[error("Failed to convert from slice")]
    TryFromSlice(#[from] std::array::TryFromSliceError),
    #[error("An I/O error occurred")]
    Io(#[from] tokio::io::Error),
    #[error("Failed to convert UTF-8 bytes to String")]
    FromUtf8(#[from] std::string::FromUtf8Error),
    #[error("Discord response JSON error ({category}, line {line}, column {column})")]
    SerdeJson { category: String, line: usize, column: usize },
    #[error("Discord rejected initial connection (code {0})")]
    HandshakeRejected(i64),
}

pub type Result<T, E = DiscordRPCError> = std::result::Result<T, E>;

impl From<serde_json::Error> for DiscordRPCError {
    fn from(e: serde_json::Error) -> Self { Self::SerdeJson { category: format!("{:?}", e.classify()), line: e.line(), column: e.column() } }
}
