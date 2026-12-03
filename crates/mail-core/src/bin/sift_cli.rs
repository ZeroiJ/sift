//! Checkpoint 1 CLI: syncs Gmail recent mail into a fresh SQLite DB under the app data dir
//! using `GMAIL_USER` and `GMAIL_APP_PASSWORD`, then prints threaded mail.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use mail_core::imap::{GmailImapClient, ImapBackend, SecretString};
use mail_core::model::SyncWindowDays;
use mail_core::store::{MailStore, default_db_path};
use mail_core::sync::sync_account;

#[tokio::main]
async fn main() -> Result<()> {
    let email = std::env::var("GMAIL_USER")
        .context("set GMAIL_USER to your Gmail address")?;
    let raw_pw = std::env::var("GMAIL_APP_PASSWORD")
        .context("set GMAIL_APP_PASSWORD to your 16-character Gmail App Password")?;
    let password = SecretString::new(raw_pw);

    let days: u16 = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("SIFT_SYNC_DAYS").ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(90);

    let db_path = default_db_path()?;
    for ext in ["", "-wal", "-shm"] {
        let p = std::path::PathBuf::from(format!("{}{ext}", db_path.display()));
        if p.exists() {
            std::fs::remove_file(&p)
                .with_context(|| format!("failed to reset fresh DB file at {}", p.display()))?;
        }
    }
    let mut store = MailStore::open_file(&db_path)?;

    println!("Connecting to imap.gmail.com:993 as {email}...");
    let mut client = GmailImapClient::connect_gmail(&email, &password).await?;
    println!(
        "Connected (X-GM-EXT-1={}, sync_window={}d)",
        client.has_gmail_ext(),
        days
    );

    let report = sync_account(
        &mut store,
        &mut client,
        &email,
        SyncWindowDays(days),
        |p| println!("  {}: {}/{} envelopes", p.mailbox, p.fetched, p.total_estimated),
    )
    .await?;
    let _ = client.logout().await;

    println!(
        "\nSynced {} messages into {} threads (mailbox={}, folders={}) -> {}",
        report.messages_synced,
        report.threads_updated,
        report.mailbox,
        report.mailboxes_discovered,
        db_path.display()
    );

    let threads = store.list_threads(report.account_id, 50, 0)?;
    println!("\nRecent threads ({}):", threads.len());
    for t in threads {
        let sender = t
            .participants
            .first()
            .map(String::as_str)
            .unwrap_or("(unknown)");
        let dt = DateTime::from_timestamp(t.thread.last_message_at, 0)
            .map(|d: DateTime<Utc>| d.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "-".into());
        println!(
            "  [msgs={} unread={}] {} — {} ({dt})",
            t.message_count, t.thread.unread_count, t.thread.subject, sender
        );
    }

    Ok(())
}
