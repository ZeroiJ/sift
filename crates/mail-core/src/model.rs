//! Domain models for accounts, mailboxes, threads, messages, and sync state (§7, §8).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub name: Option<String>,
    pub email: String,
}

impl Address {
    pub fn format_display(&self) -> String {
        match &self.name {
            Some(n) if !n.trim().is_empty() => format!("{} <{}>", n.trim(), self.email),
            _ => self.email.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MailboxRole {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Spam,
    Archive,
    All,
    Starred,
    Important,
    Label,
}

impl MailboxRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Sent => "sent",
            Self::Drafts => "drafts",
            Self::Trash => "trash",
            Self::Spam => "spam",
            Self::Archive => "archive",
            Self::All => "all",
            Self::Starred => "starred",
            Self::Important => "important",
            Self::Label => "label",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "inbox" => Self::Inbox,
            "sent" => Self::Sent,
            "drafts" => Self::Drafts,
            "trash" => Self::Trash,
            "spam" => Self::Spam,
            "archive" => Self::Archive,
            "all" => Self::All,
            "starred" => Self::Starred,
            "important" => Self::Important,
            _ => Self::Label,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: i64,
    pub email: String,
    pub display_name: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mailbox {
    pub id: i64,
    pub account_id: i64,
    /// Decoded display/IMAP name (e.g., `INBOX`, `[Gmail]/All Mail`, `Café`).
    pub name: String,
    /// Raw wire IMAP mailbox name used in `SELECT` (e.g., Modified UTF-7).
    pub raw_name: String,
    pub delimiter: Option<String>,
    pub role: MailboxRole,
    pub uidvalidity: Option<u32>,
    pub uidnext: Option<u32>,
    pub last_synced_at: Option<i64>,
}

/// Discovered remote IMAP folder before database persistence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredMailbox {
    /// Raw IMAP mailbox name used in wire `SELECT` commands (e.g., Modified UTF-7).
    pub raw_name: String,
    /// Human-readable UTF-8 mailbox name.
    pub display_name: String,
    pub delimiter: Option<String>,
    pub role: MailboxRole,
    pub selectable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedMailbox {
    pub uidvalidity: u32,
    pub uidnext: u32,
    pub exists: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: i64,
    pub account_id: i64,
    pub gmail_thread_id: Option<u64>,
    pub subject: String,
    pub last_message_at: i64,
    pub unread_count: u32,
    pub starred: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub thread: Thread,
    pub message_count: u32,
    pub participants: Vec<String>,
    pub snippet: String,
    pub labels: Vec<String>,
    pub has_attachments: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedBody {
    pub uid: u32,
    pub raw: Vec<u8>,
}

/// Mailbox/label filter for querying locally synced threads (§7, §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadFilter {
    Inbox,
    Unread,
    Starred,
    Sent,
    Drafts,
    AllMail,
    Label(String),
}

impl ThreadFilter {
    pub fn title(&self) -> &str {
        match self {
            Self::Inbox => "Inbox",
            Self::Unread => "Unread",
            Self::Starred => "Starred",
            Self::Sent => "Sent",
            Self::Drafts => "Drafts",
            Self::AllMail => "All Mail",
            Self::Label(name) => name.as_str(),
        }
    }
}

/// Returns `true` for Gmail system labels that should stay hidden from user label chip rows.
pub fn is_system_label(label: &str) -> bool {
    let lower = label.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "\\inbox"
            | "\\sent"
            | "\\draft"
            | "\\drafts"
            | "\\starred"
            | "\\important"
            | "\\all"
            | "\\spam"
            | "\\trash"
    ) || lower.starts_with("[gmail]/")
        || lower.starts_with("[google mail]/")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: i64,
    pub account_id: i64,
    pub thread_id: i64,
    pub mailbox_id: i64,
    pub uid: u32,
    pub gmail_msg_id: Option<u64>,
    pub gmail_thread_id: Option<u64>,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references_hdr: Option<String>,
    pub from_addr: Option<String>,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub bcc_addrs: Vec<String>,
    pub subject: String,
    pub sent_at: Option<i64>,
    pub internal_date: Option<i64>,
    pub snippet: Option<String>,
    pub flags: Vec<String>,
    pub labels: Vec<String>,
    pub has_attachments: bool,
    pub body_fetched: bool,
    pub body_text: Option<String>,
    pub body_html: Option<String>,
    pub raw_path: Option<String>,
}

/// Fetched IMAP message envelope + metadata before DB upsert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedEnvelope {
    pub uid: u32,
    pub gmail_msg_id: Option<u64>,
    pub gmail_thread_id: Option<u64>,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references_hdr: Option<String>,
    pub from_addr: Option<String>,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub bcc_addrs: Vec<String>,
    pub subject: String,
    pub sent_at: Option<i64>,
    pub internal_date: Option<i64>,
    pub flags: Vec<String>,
    pub labels: Vec<String>,
    pub rfc822_size: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncWindowDays(pub u16);

impl Default for SyncWindowDays {
    fn default() -> Self {
        Self(90)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncProgress {
    pub mailbox: String,
    pub fetched: usize,
    pub total_estimated: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub account_id: i64,
    pub mailbox: String,
    pub mailboxes_discovered: usize,
    pub messages_synced: usize,
    pub threads_updated: usize,
    pub uidvalidity_reset: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub message_id: i64,
    pub thread_id: i64,
    pub subject: String,
    pub from_addr: Option<String>,
    pub internal_date: Option<i64>,
    pub snippet: String,
}
