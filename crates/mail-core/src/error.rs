use thiserror::Error;

#[derive(Debug, Error)]
pub enum MailCoreError {
    #[error("HTML input exceeds maximum allowed size ({actual} bytes > {limit} bytes)")]
    HtmlTooLarge { actual: usize, limit: usize },

    #[error("message UID {uid} exceeds maximum allowed size ({actual} bytes > {limit} bytes)")]
    MessageTooLarge { uid: u32, actual: usize, limit: usize },

    #[error("MIME parse error: {0}")]
    Mime(String),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("invalid credentials (check email and Gmail app password)")]
    AuthInvalidCredentials,

    #[error("IMAP access is disabled in Gmail settings")]
    ImapDisabled,

    #[error("Gmail requires a 16-character App Password (2-Step Verification must be enabled)")]
    AppPasswordRequired,

    #[error("account uses Google Advanced Protection or blocks app passwords")]
    AdvancedProtection,

    #[error("IMAP protocol error: {0}")]
    Imap(String),

    #[error("TLS / network error: {0}")]
    Network(String),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("account not found: {0}")]
    AccountNotFound(String),

    #[error("mailbox not found: {0}")]
    MailboxNotFound(String),
}
