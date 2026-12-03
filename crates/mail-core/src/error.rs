use thiserror::Error;

#[derive(Debug, Error)]
pub enum MailCoreError {
    #[error("HTML input exceeds maximum allowed size ({actual} bytes > {limit} bytes)")]
    HtmlTooLarge { actual: usize, limit: usize },

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
}
