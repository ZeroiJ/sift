//! SQLite persistence, schema migrations, and FTS5 local search (§7).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::Utc;
use directories::ProjectDirs;
use rusqlite::{Connection, OptionalExtension, params};

use crate::error::MailCoreError;
use crate::mime::html_to_plain_text;
use crate::model::{
    Account, DiscoveredMailbox, FetchedEnvelope, Mailbox, MailboxRole, Message, SearchHit, Thread,
    ThreadFilter, ThreadSummary, is_system_label,
};
use crate::thread::{extract_message_ids, normalize_subject};

const CURRENT_SCHEMA_VERSION: i64 = 2;

pub type SyncCursor = (Option<u32>, Option<u32>);
pub type UnfetchedMessageLoc = (i64, i64, String, u32);

/// Returns the standard per-user database path (`%LOCALAPPDATA%/sift/SiftMail/data/sift.db` on Windows).
pub fn default_db_path() -> Result<PathBuf, MailCoreError> {
    let dirs = ProjectDirs::from("com", "sift", "SiftMail")
        .ok_or_else(|| MailCoreError::Imap("could not resolve application data directory".into()))?;
    let data_dir = dirs.data_local_dir();
    std::fs::create_dir_all(data_dir)
        .map_err(|e| MailCoreError::Imap(format!("failed to create data dir: {e}")))?;
    Ok(data_dir.join("sift.db"))
}

pub struct MailStore {
    conn: Connection,
}

impl MailStore {
    pub fn open_in_memory() -> Result<Self, MailCoreError> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn, false)
    }

    pub fn open_file(path: impl AsRef<Path>) -> Result<Self, MailCoreError> {
        if let Some(parent) = path.as_ref().parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| MailCoreError::Imap(format!("failed to create DB parent dir: {e}")))?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn, true)
    }

    fn init(conn: Connection, enable_wal: bool) -> Result<Self, MailCoreError> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        if enable_wal {
            conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        }
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn migrate(&mut self) -> Result<(), MailCoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version    INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );",
        )?;

        let current: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;

        if current < 1 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS accounts (
                    id           INTEGER PRIMARY KEY,
                    email        TEXT NOT NULL UNIQUE,
                    display_name TEXT,
                    created_at   INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS mailboxes (
                    id             INTEGER PRIMARY KEY,
                    account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                    name           TEXT NOT NULL,
                    delimiter      TEXT,
                    role           TEXT,
                    uidvalidity    INTEGER,
                    uidnext        INTEGER,
                    last_synced_at INTEGER,
                    UNIQUE(account_id, name)
                );

                CREATE TABLE IF NOT EXISTS threads (
                    id              INTEGER PRIMARY KEY,
                    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                    gmail_thread_id INTEGER,
                    subject         TEXT,
                    last_message_at INTEGER,
                    unread_count    INTEGER NOT NULL DEFAULT 0,
                    starred         INTEGER NOT NULL DEFAULT 0,
                    UNIQUE(account_id, gmail_thread_id)
                );

                CREATE TABLE IF NOT EXISTS messages (
                    id              INTEGER PRIMARY KEY,
                    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                    thread_id       INTEGER REFERENCES threads(id) ON DELETE CASCADE,
                    mailbox_id      INTEGER REFERENCES mailboxes(id),
                    uid             INTEGER,
                    gmail_msg_id    INTEGER,
                    gmail_thread_id INTEGER,
                    message_id      TEXT,
                    in_reply_to     TEXT,
                    references_hdr  TEXT,
                    from_addr       TEXT,
                    to_addrs        TEXT,
                    cc_addrs        TEXT,
                    bcc_addrs       TEXT,
                    subject         TEXT,
                    sent_at         INTEGER,
                    internal_date   INTEGER,
                    snippet         TEXT,
                    flags           TEXT,
                    labels          TEXT,
                    has_attachments INTEGER NOT NULL DEFAULT 0,
                    body_fetched    INTEGER NOT NULL DEFAULT 0,
                    body_text       TEXT,
                    body_html       TEXT,
                    raw_path        TEXT,
                    UNIQUE(account_id, mailbox_id, uid)
                );

                CREATE INDEX IF NOT EXISTS idx_messages_thread
                    ON messages(thread_id);
                CREATE INDEX IF NOT EXISTS idx_messages_mailbox_date
                    ON messages(mailbox_id, internal_date DESC);
                CREATE INDEX IF NOT EXISTS idx_messages_gmail_thrid
                    ON messages(account_id, gmail_thread_id);
                CREATE INDEX IF NOT EXISTS idx_messages_msg_id
                    ON messages(account_id, message_id);

                CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                    subject, from_addr, to_addrs, body_text,
                    content='messages', content_rowid='id'
                );

                CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                    INSERT INTO messages_fts(rowid, subject, from_addr, to_addrs, body_text)
                    VALUES (
                        new.id,
                        COALESCE(new.subject, ''),
                        COALESCE(new.from_addr, ''),
                        COALESCE(new.to_addrs, ''),
                        COALESCE(new.body_text, '')
                    );
                END;

                CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                    INSERT INTO messages_fts(messages_fts, rowid, subject, from_addr, to_addrs, body_text)
                    VALUES (
                        'delete',
                        old.id,
                        COALESCE(old.subject, ''),
                        COALESCE(old.from_addr, ''),
                        COALESCE(old.to_addrs, ''),
                        COALESCE(old.body_text, '')
                    );
                END;

                CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
                    INSERT INTO messages_fts(messages_fts, rowid, subject, from_addr, to_addrs, body_text)
                    VALUES (
                        'delete',
                        old.id,
                        COALESCE(old.subject, ''),
                        COALESCE(old.from_addr, ''),
                        COALESCE(old.to_addrs, ''),
                        COALESCE(old.body_text, '')
                    );
                    INSERT INTO messages_fts(rowid, subject, from_addr, to_addrs, body_text)
                    VALUES (
                        new.id,
                        COALESCE(new.subject, ''),
                        COALESCE(new.from_addr, ''),
                        COALESCE(new.to_addrs, ''),
                        COALESCE(new.body_text, '')
                    );
                END;

                CREATE TABLE IF NOT EXISTS sync_state (
                    account_id  INTEGER NOT NULL,
                    mailbox_id  INTEGER NOT NULL,
                    uidvalidity INTEGER,
                    last_uid    INTEGER,
                    PRIMARY KEY (account_id, mailbox_id)
                );
                ",
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (1, ?1)",
                params![Utc::now().timestamp()],
            )?;
            tx.commit()?;
        }

        if current < 2 {
            let tx = self.conn.transaction()?;
            let has_raw_name = {
                let mut stmt = tx.prepare("PRAGMA table_info(mailboxes)")?;
                let mut cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
                cols.any(|r| r.is_ok_and(|name| name == "raw_name"))
            };
            if !has_raw_name {
                tx.execute_batch("ALTER TABLE mailboxes ADD COLUMN raw_name TEXT;")?;
            }
            tx.execute_batch("UPDATE mailboxes SET raw_name = name WHERE raw_name IS NULL;")?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                params![CURRENT_SCHEMA_VERSION, Utc::now().timestamp()],
            )?;
            tx.commit()?;
        }

        Ok(())
    }

    pub fn first_account(&self) -> Result<Option<Account>, MailCoreError> {
        self.conn
            .query_row(
                "SELECT id, email, display_name, created_at FROM accounts ORDER BY id ASC LIMIT 1",
                [],
                |row| {
                    Ok(Account {
                        id: row.get(0)?,
                        email: row.get(1)?,
                        display_name: row.get(2)?,
                        created_at: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn upsert_account(
        &self,
        email: &str,
        display_name: Option<&str>,
    ) -> Result<Account, MailCoreError> {
        let normalized_email = email.trim().to_ascii_lowercase();
        let now = Utc::now().timestamp();
        self.conn.execute(
            "INSERT INTO accounts(email, display_name, created_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(email) DO UPDATE SET
               display_name = COALESCE(excluded.display_name, accounts.display_name)",
            params![normalized_email, display_name, now],
        )?;
        self.get_account_by_email(&normalized_email)?
            .ok_or_else(|| MailCoreError::AccountNotFound(normalized_email))
    }

    pub fn get_account_by_email(&self, email: &str) -> Result<Option<Account>, MailCoreError> {
        let normalized = email.trim().to_ascii_lowercase();
        self.conn
            .query_row(
                "SELECT id, email, display_name, created_at FROM accounts WHERE email = ?1",
                params![normalized],
                |row| {
                    Ok(Account {
                        id: row.get(0)?,
                        email: row.get(1)?,
                        display_name: row.get(2)?,
                        created_at: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn upsert_mailboxes(
        &mut self,
        account_id: i64,
        discovered: &[DiscoveredMailbox],
    ) -> Result<Vec<Mailbox>, MailCoreError> {
        let tx = self.conn.transaction()?;
        for mb in discovered {
            tx.execute(
                "INSERT INTO mailboxes(account_id, name, raw_name, delimiter, role)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account_id, name) DO UPDATE SET
                   raw_name = excluded.raw_name,
                   delimiter = COALESCE(excluded.delimiter, mailboxes.delimiter),
                   role = excluded.role",
                params![
                    account_id,
                    mb.display_name,
                    mb.raw_name,
                    mb.delimiter.as_deref(),
                    mb.role.as_str()
                ],
            )?;
        }
        tx.commit()?;
        self.list_mailboxes(account_id)
    }

    pub fn list_mailboxes(&self, account_id: i64) -> Result<Vec<Mailbox>, MailCoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, name, COALESCE(raw_name, name), delimiter, role, uidvalidity, uidnext, last_synced_at
             FROM mailboxes WHERE account_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![account_id], |row| {
            let role_str: Option<String> = row.get(5)?;
            Ok(Mailbox {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                raw_name: row.get(3)?,
                delimiter: row.get(4)?,
                role: MailboxRole::from_db(role_str.as_deref().unwrap_or("label")),
                uidvalidity: row.get::<_, Option<i64>>(6)?.map(|v| v as u32),
                uidnext: row.get::<_, Option<i64>>(7)?.map(|v| v as u32),
                last_synced_at: row.get(8)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_sync_state(
        &self,
        account_id: i64,
        mailbox_id: i64,
    ) -> Result<Option<SyncCursor>, MailCoreError> {
        self.conn
            .query_row(
                "SELECT uidvalidity, last_uid FROM sync_state
                 WHERE account_id = ?1 AND mailbox_id = ?2",
                params![account_id, mailbox_id],
                |row| {
                    let uv: Option<i64> = row.get(0)?;
                    let lu: Option<i64> = row.get(1)?;
                    Ok((uv.map(|v| v as u32), lu.map(|v| v as u32)))
                },
            )
            .optional()
            .map_err(Into::into)
    }

    /// Clears cached messages and resets `sync_state` for a mailbox when `UIDVALIDITY` changes (§8).
    pub fn reset_mailbox_sync_state(
        &mut self,
        account_id: i64,
        mailbox_id: i64,
        new_uidvalidity: u32,
    ) -> Result<(), MailCoreError> {
        let tx = self.conn.transaction()?;
        let affected_threads: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT DISTINCT thread_id FROM messages
                 WHERE account_id = ?1 AND mailbox_id = ?2 AND thread_id IS NOT NULL",
            )?;
            let rows = stmt.query_map(params![account_id, mailbox_id], |r| r.get(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        tx.execute(
            "DELETE FROM messages WHERE account_id = ?1 AND mailbox_id = ?2",
            params![account_id, mailbox_id],
        )?;
        tx.execute(
            "INSERT INTO sync_state(account_id, mailbox_id, uidvalidity, last_uid)
             VALUES (?1, ?2, ?3, NULL)
             ON CONFLICT(account_id, mailbox_id) DO UPDATE SET
               uidvalidity = excluded.uidvalidity,
               last_uid = NULL",
            params![account_id, mailbox_id, new_uidvalidity as i64],
        )?;
        tx.execute(
            "UPDATE mailboxes SET uidvalidity = ?1, uidnext = NULL WHERE id = ?2",
            params![new_uidvalidity as i64, mailbox_id],
        )?;
        for tid in affected_threads {
            Self::recompute_thread_stats_tx(&tx, tid)?;
        }
        tx.execute(
            "DELETE FROM threads WHERE account_id = ?1
             AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.thread_id = threads.id)",
            params![account_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_mailbox_sync_progress(
        &self,
        account_id: i64,
        mailbox_id: i64,
        uidvalidity: u32,
        uidnext: u32,
        last_uid: Option<u32>,
    ) -> Result<(), MailCoreError> {
        let now = Utc::now().timestamp();
        self.conn.execute(
            "UPDATE mailboxes
             SET uidvalidity = ?1, uidnext = ?2, last_synced_at = ?3
             WHERE id = ?4",
            params![uidvalidity as i64, uidnext as i64, now, mailbox_id],
        )?;
        self.conn.execute(
            "INSERT INTO sync_state(account_id, mailbox_id, uidvalidity, last_uid)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id, mailbox_id) DO UPDATE SET
               uidvalidity = excluded.uidvalidity,
               last_uid = COALESCE(excluded.last_uid, sync_state.last_uid)",
            params![
                account_id,
                mailbox_id,
                uidvalidity as i64,
                last_uid.map(|u| u as i64)
            ],
        )?;
        Ok(())
    }

    /// Upserts a batch of fetched message envelopes into `threads` and `messages`,
    /// recomputing thread rollups (`unread_count`, `starred`, `last_message_at`, `subject`).
    /// Returns the distinct thread IDs touched.
    pub fn upsert_envelopes(
        &mut self,
        account_id: i64,
        mailbox_id: i64,
        envelopes: &[FetchedEnvelope],
    ) -> Result<Vec<i64>, MailCoreError> {
        let tx = self.conn.transaction()?;
        let mut touched_threads = HashSet::new();

        for env in envelopes {
            let thread_id = Self::resolve_or_create_thread_tx(&tx, account_id, env)?;
            touched_threads.insert(thread_id);

            let to_json = serde_json::to_string(&env.to_addrs)?;
            let cc_json = serde_json::to_string(&env.cc_addrs)?;
            let bcc_json = serde_json::to_string(&env.bcc_addrs)?;
            let flags_json = serde_json::to_string(&env.flags)?;
            let labels_json = serde_json::to_string(&env.labels)?;

            tx.execute(
                "INSERT INTO messages(
                    account_id, thread_id, mailbox_id, uid, gmail_msg_id, gmail_thread_id,
                    message_id, in_reply_to, references_hdr, from_addr, to_addrs, cc_addrs, bcc_addrs,
                    subject, sent_at, internal_date, flags, labels
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                 ON CONFLICT(account_id, mailbox_id, uid) DO UPDATE SET
                    thread_id = excluded.thread_id,
                    gmail_msg_id = COALESCE(excluded.gmail_msg_id, messages.gmail_msg_id),
                    gmail_thread_id = COALESCE(excluded.gmail_thread_id, messages.gmail_thread_id),
                    message_id = COALESCE(excluded.message_id, messages.message_id),
                    in_reply_to = COALESCE(excluded.in_reply_to, messages.in_reply_to),
                    references_hdr = COALESCE(excluded.references_hdr, messages.references_hdr),
                    from_addr = COALESCE(excluded.from_addr, messages.from_addr),
                    to_addrs = excluded.to_addrs,
                    cc_addrs = excluded.cc_addrs,
                    bcc_addrs = excluded.bcc_addrs,
                    subject = excluded.subject,
                    sent_at = COALESCE(excluded.sent_at, messages.sent_at),
                    internal_date = COALESCE(excluded.internal_date, messages.internal_date),
                    flags = excluded.flags,
                    labels = excluded.labels",
                params![
                    account_id,
                    thread_id,
                    mailbox_id,
                    env.uid as i64,
                    env.gmail_msg_id.map(|v| v as i64),
                    env.gmail_thread_id.map(|v| v as i64),
                    env.message_id.as_deref(),
                    env.in_reply_to.as_deref(),
                    env.references_hdr.as_deref(),
                    env.from_addr.as_deref(),
                    to_json,
                    cc_json,
                    bcc_json,
                    env.subject,
                    env.sent_at,
                    env.internal_date,
                    flags_json,
                    labels_json,
                ],
            )?;
        }

        for &tid in &touched_threads {
            Self::recompute_thread_stats_tx(&tx, tid)?;
        }
        tx.commit()?;
        Ok(touched_threads.into_iter().collect())
    }

    fn resolve_or_create_thread_tx(
        tx: &rusqlite::Transaction<'_>,
        account_id: i64,
        env: &FetchedEnvelope,
    ) -> Result<i64, MailCoreError> {
        if let Some(gm_thrid) = env.gmail_thread_id {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM threads WHERE account_id = ?1 AND gmail_thread_id = ?2",
                    params![account_id, gm_thrid as i64],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                return Ok(id);
            }
            let subj = normalize_subject(&env.subject);
            let ts = env.internal_date.or(env.sent_at).unwrap_or(0);
            tx.execute(
                "INSERT INTO threads(account_id, gmail_thread_id, subject, last_message_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![account_id, gm_thrid as i64, subj, ts],
            )?;
            return Ok(tx.last_insert_rowid());
        }

        // Fallback when X-GM-THRID is absent: match by referenced Message-ID, then normalized subject.
        let mut candidate_ids: Vec<String> = Vec::new();
        if let Some(irt) = &env.in_reply_to {
            candidate_ids.extend(extract_message_ids(irt));
        }
        if let Some(refs) = &env.references_hdr {
            candidate_ids.extend(extract_message_ids(refs));
        }
        for cid in &candidate_ids {
            let found: Option<i64> = tx
                .query_row(
                    "SELECT thread_id FROM messages
                     WHERE account_id = ?1 AND message_id = ?2 AND thread_id IS NOT NULL
                     LIMIT 1",
                    params![account_id, cid],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(tid) = found {
                return Ok(tid);
            }
        }

        let subj = normalize_subject(&env.subject);
        if !subj.is_empty()
            && let Some(existing) = tx
                .query_row(
                    "SELECT id FROM threads
                     WHERE account_id = ?1 AND gmail_thread_id IS NULL AND lower(subject) = lower(?2)
                     LIMIT 1",
                    params![account_id, subj],
                    |row| row.get(0),
                )
                .optional()?
        {
            return Ok(existing);
        }

        let ts = env.internal_date.or(env.sent_at).unwrap_or(0);
        tx.execute(
            "INSERT INTO threads(account_id, gmail_thread_id, subject, last_message_at)
             VALUES (?1, NULL, ?2, ?3)",
            params![account_id, subj, ts],
        )?;
        Ok(tx.last_insert_rowid())
    }

    fn recompute_thread_stats_tx(
        tx: &rusqlite::Transaction<'_>,
        thread_id: i64,
    ) -> Result<(), MailCoreError> {
        let mut stmt = tx.prepare(
            "SELECT subject, COALESCE(internal_date, sent_at, 0), flags, labels
             FROM messages WHERE thread_id = ?1 ORDER BY COALESCE(internal_date, sent_at, 0) ASC",
        )?;
        let rows = stmt.query_map(params![thread_id], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;

        let mut unread = 0u32;
        let mut starred = false;
        let mut last_ts = 0i64;
        let mut best_subject = String::new();

        for item in rows {
            let (subj, ts, flags_raw, labels_raw) = item?;
            last_ts = last_ts.max(ts);
            if best_subject.is_empty()
                && let Some(s) = subj
            {
                let norm = normalize_subject(&s);
                if !norm.is_empty() {
                    best_subject = norm;
                } else if !s.trim().is_empty() {
                    best_subject = s;
                }
            }
            let flags: Vec<String> = flags_raw
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            let labels: Vec<String> = labels_raw
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();

            if !flags.iter().any(|f| f.eq_ignore_ascii_case("\\Seen")) {
                unread += 1;
            }
            if flags.iter().any(|f| f.eq_ignore_ascii_case("\\Flagged"))
                || labels.iter().any(|l| l.eq_ignore_ascii_case("\\Starred"))
            {
                starred = true;
            }
        }
        drop(stmt);

        tx.execute(
            "UPDATE threads
             SET subject = COALESCE(NULLIF(?1, ''), subject),
                 last_message_at = ?2,
                 unread_count = ?3,
                 starred = ?4
             WHERE id = ?5",
            params![
                best_subject,
                last_ts,
                unread as i64,
                if starred { 1 } else { 0 },
                thread_id
            ],
        )?;
        Ok(())
    }

    pub fn update_message_body(
        &self,
        account_id: i64,
        mailbox_id: i64,
        uid: u32,
        text: Option<&str>,
        html: Option<&str>,
        has_attachments: bool,
    ) -> Result<bool, MailCoreError> {
        let snippet = make_snippet(text, html);
        let changed = self.conn.execute(
            "UPDATE messages
             SET body_text = ?1,
                 body_html = ?2,
                 has_attachments = ?3,
                 body_fetched = 1,
                 snippet = CASE WHEN ?4 != '' THEN ?4 ELSE snippet END
             WHERE account_id = ?5 AND mailbox_id = ?6 AND uid = ?7",
            params![
                text,
                html,
                if has_attachments { 1i64 } else { 0i64 },
                snippet,
                account_id,
                mailbox_id,
                uid as i64,
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn get_message_uid_row(
        &self,
        account_id: i64,
        mailbox_id: i64,
        uid: u32,
    ) -> Result<Option<UnfetchedMessageLoc>, MailCoreError> {
        self.conn
            .query_row(
                "SELECT m.id, mb.id, COALESCE(mb.raw_name, mb.name), m.uid
                 FROM messages m
                 JOIN mailboxes mb ON mb.id = m.mailbox_id
                 WHERE m.account_id = ?1 AND m.mailbox_id = ?2 AND m.uid = ?3",
                params![account_id, mailbox_id, uid as i64],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)? as u32,
                    ))
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_thread_unfetched(
        &self,
        thread_id: i64,
    ) -> Result<Vec<UnfetchedMessageLoc>, MailCoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT m.id, mb.id, COALESCE(mb.raw_name, mb.name), m.uid
             FROM messages m
             JOIN mailboxes mb ON mb.id = m.mailbox_id
             WHERE m.thread_id = ?1 AND m.body_fetched = 0 AND m.uid IS NOT NULL
             ORDER BY COALESCE(m.internal_date, m.sent_at, 0) ASC, m.id ASC",
        )?;
        let rows = stmt.query_map(params![thread_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)? as u32,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn list_threads(
        &self,
        account_id: i64,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ThreadSummary>, MailCoreError> {
        self.list_threads_filtered(account_id, &ThreadFilter::AllMail, limit, offset)
    }

    pub fn list_threads_filtered(
        &self,
        account_id: i64,
        filter: &ThreadFilter,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ThreadSummary>, MailCoreError> {
        let (predicate, extra_label) = filter_predicate(filter, "?4");
        let sql = format!(
            "SELECT t.id, t.account_id, t.gmail_thread_id, COALESCE(t.subject, ''),
                    COALESCE(t.last_message_at, 0), t.unread_count, t.starred
             FROM threads t
             WHERE t.account_id = ?1 {predicate}
             ORDER BY t.last_message_at DESC, t.id DESC
             LIMIT ?2 OFFSET ?3"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mapper = |row: &rusqlite::Row<'_>| {
            Ok(Thread {
                id: row.get(0)?,
                account_id: row.get(1)?,
                gmail_thread_id: row.get::<_, Option<i64>>(2)?.map(|v| v as u64),
                subject: row.get(3)?,
                last_message_at: row.get(4)?,
                unread_count: row.get::<_, i64>(5)? as u32,
                starred: row.get::<_, i64>(6)? != 0,
            })
        };
        let thread_rows = match extra_label {
            Some(label) => stmt
                .query_map(
                    params![account_id, limit as i64, offset as i64, label],
                    mapper,
                )?
                .collect::<Result<Vec<_>, _>>()?,
            None => stmt
                .query_map(params![account_id, limit as i64, offset as i64], mapper)?
                .collect::<Result<Vec<_>, _>>()?,
        };
        self.summarize_threads(thread_rows)
    }

    pub fn count_threads(
        &self,
        account_id: i64,
        filter: &ThreadFilter,
    ) -> Result<usize, MailCoreError> {
        let (predicate, extra_label) = filter_predicate(filter, "?2");
        let sql = format!("SELECT COUNT(*) FROM threads t WHERE t.account_id = ?1 {predicate}");
        let count: i64 = match extra_label {
            Some(label) => self
                .conn
                .query_row(&sql, params![account_id, label], |row| row.get(0))?,
            None => self
                .conn
                .query_row(&sql, params![account_id], |row| row.get(0))?,
        };
        Ok(count.max(0) as usize)
    }

    pub fn list_user_labels(&self, account_id: i64) -> Result<Vec<(String, usize)>, MailCoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT j.value, COUNT(DISTINCT m.thread_id) AS cnt
             FROM messages m, json_each(COALESCE(m.labels, '[]')) j
             WHERE m.account_id = ?1 AND m.thread_id IS NOT NULL
             GROUP BY j.value
             ORDER BY cnt DESC, j.value ASC",
        )?;
        let rows = stmt.query_map(params![account_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as usize))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (label, count) = item?;
            if !is_system_label(&label) {
                out.push((label, count));
            }
        }
        Ok(out)
    }

    /// Global FTS5 search over all synced mail in `account_id`, deduplicated per thread and
    /// ordered by best `bm25` relevance then latest activity.
    pub fn search_threads(
        &self,
        account_id: i64,
        raw_query: &str,
        limit: usize,
    ) -> Result<Vec<ThreadSummary>, MailCoreError> {
        let Some(fts_query) = sanitize_fts_query(raw_query) else {
            return Ok(Vec::new());
        };
        let fetch_rows = (limit.saturating_mul(4)).max(limit).max(32);
        let mut stmt = self.conn.prepare(
            "SELECT m.thread_id
             FROM messages_fts
             JOIN messages m ON m.id = messages_fts.rowid
             WHERE messages_fts MATCH ?1 AND m.account_id = ?2 AND m.thread_id IS NOT NULL
             ORDER BY bm25(messages_fts) ASC, COALESCE(m.internal_date, m.sent_at, 0) DESC
             LIMIT ?3",
        )?;
        let hit_thread_ids: Vec<i64> = stmt
            .query_map(params![fts_query, account_id, fetch_rows as i64], |row| {
                row.get::<_, i64>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut seen = HashSet::new();
        let mut ordered_ids = Vec::new();
        for tid in hit_thread_ids {
            if seen.insert(tid) {
                ordered_ids.push(tid);
                if ordered_ids.len() >= limit {
                    break;
                }
            }
        }

        let mut thread_rows = Vec::with_capacity(ordered_ids.len());
        for tid in ordered_ids {
            if let Some(thread) = self
                .conn
                .query_row(
                    "SELECT id, account_id, gmail_thread_id, COALESCE(subject, ''),
                            COALESCE(last_message_at, 0), unread_count, starred
                     FROM threads WHERE id = ?1",
                    params![tid],
                    |row| {
                        Ok(Thread {
                            id: row.get(0)?,
                            account_id: row.get(1)?,
                            gmail_thread_id: row.get::<_, Option<i64>>(2)?.map(|v| v as u64),
                            subject: row.get(3)?,
                            last_message_at: row.get(4)?,
                            unread_count: row.get::<_, i64>(5)? as u32,
                            starred: row.get::<_, i64>(6)? != 0,
                        })
                    },
                )
                .optional()?
            {
                thread_rows.push(thread);
            }
        }
        self.summarize_threads(thread_rows)
    }

    fn summarize_threads(&self, thread_rows: Vec<Thread>) -> Result<Vec<ThreadSummary>, MailCoreError> {
        let mut summaries = Vec::with_capacity(thread_rows.len());
        for thread in thread_rows {
            let msgs = self.list_thread_messages(thread.id)?;
            let message_count = msgs.len() as u32;
            let has_attachments = msgs.iter().any(|m| m.has_attachments);
            let mut participants = Vec::new();
            let mut labels_set = HashSet::new();
            let mut snippet = String::new();
            for m in &msgs {
                if let Some(from) = &m.from_addr
                    && !participants.contains(from)
                {
                    participants.push(from.clone());
                }
                for l in &m.labels {
                    labels_set.insert(l.clone());
                }
                if let Some(sn) = &m.snippet
                    && !sn.is_empty()
                {
                    snippet = sn.clone();
                } else if let Some(body) = &m.body_text
                    && !body.trim().is_empty()
                {
                    snippet = make_snippet(Some(body), None);
                }
            }
            let mut labels: Vec<String> = labels_set.into_iter().collect();
            labels.sort();
            summaries.push(ThreadSummary {
                thread,
                message_count,
                participants,
                snippet,
                labels,
                has_attachments,
            });
        }
        Ok(summaries)
    }

    pub fn list_thread_messages(&self, thread_id: i64) -> Result<Vec<Message>, MailCoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, thread_id, mailbox_id, uid, gmail_msg_id, gmail_thread_id,
                    message_id, in_reply_to, references_hdr, from_addr, to_addrs, cc_addrs, bcc_addrs,
                    COALESCE(subject, ''), sent_at, internal_date, snippet, flags, labels,
                    has_attachments, body_fetched, body_text, body_html, raw_path
             FROM messages
             WHERE thread_id = ?1
             ORDER BY COALESCE(internal_date, sent_at, 0) ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![thread_id], |row| {
            let to_json: Option<String> = row.get(11)?;
            let cc_json: Option<String> = row.get(12)?;
            let bcc_json: Option<String> = row.get(13)?;
            let flags_json: Option<String> = row.get(18)?;
            let labels_json: Option<String> = row.get(19)?;
            Ok(Message {
                id: row.get(0)?,
                account_id: row.get(1)?,
                thread_id: row.get::<_, Option<i64>>(2)?.unwrap_or(thread_id),
                mailbox_id: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                uid: row.get::<_, Option<i64>>(4)?.unwrap_or(0) as u32,
                gmail_msg_id: row.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                gmail_thread_id: row.get::<_, Option<i64>>(6)?.map(|v| v as u64),
                message_id: row.get(7)?,
                in_reply_to: row.get(8)?,
                references_hdr: row.get(9)?,
                from_addr: row.get(10)?,
                to_addrs: decode_json_vec(to_json),
                cc_addrs: decode_json_vec(cc_json),
                bcc_addrs: decode_json_vec(bcc_json),
                subject: row.get(14)?,
                sent_at: row.get(15)?,
                internal_date: row.get(16)?,
                snippet: row.get(17)?,
                flags: decode_json_vec(flags_json),
                labels: decode_json_vec(labels_json),
                has_attachments: row.get::<_, i64>(20)? != 0,
                body_fetched: row.get::<_, i64>(21)? != 0,
                body_text: row.get(22)?,
                body_html: row.get(23)?,
                raw_path: row.get(24)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Searches local messages via FTS5 across `subject`, `from_addr`, `to_addrs`, and `body_text`.
    pub fn search_messages(
        &self,
        account_id: i64,
        raw_query: &str,
        limit: usize,
    ) -> Result<Vec<SearchHit>, MailCoreError> {
        let Some(fts_query) = sanitize_fts_query(raw_query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT m.id, COALESCE(m.thread_id, 0), COALESCE(m.subject, ''), m.from_addr,
                    m.internal_date, COALESCE(m.snippet, '')
             FROM messages_fts
             JOIN messages m ON m.id = messages_fts.rowid
             WHERE messages_fts MATCH ?1 AND m.account_id = ?2
             ORDER BY bm25(messages_fts), COALESCE(m.internal_date, 0) DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![fts_query, account_id, limit as i64], |row| {
            Ok(SearchHit {
                message_id: row.get(0)?,
                thread_id: row.get(1)?,
                subject: row.get(2)?,
                from_addr: row.get(3)?,
                internal_date: row.get(4)?,
                snippet: row.get(5)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }
}

fn decode_json_vec(raw: Option<String>) -> Vec<String> {
    raw.as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default()
}

fn filter_predicate<'a>(filter: &'a ThreadFilter, label_param: &str) -> (String, Option<&'a str>) {
    match filter {
        ThreadFilter::Inbox => (
            "AND EXISTS (SELECT 1 FROM messages m, json_each(COALESCE(m.labels, '[]')) j \
             WHERE m.thread_id = t.id AND lower(j.value) = '\\inbox')"
                .into(),
            None,
        ),
        ThreadFilter::Sent => (
            "AND EXISTS (SELECT 1 FROM messages m, json_each(COALESCE(m.labels, '[]')) j \
             WHERE m.thread_id = t.id AND lower(j.value) = '\\sent')"
                .into(),
            None,
        ),
        ThreadFilter::Drafts => (
            "AND EXISTS (SELECT 1 FROM messages m, json_each(COALESCE(m.labels, '[]')) j \
             WHERE m.thread_id = t.id AND lower(j.value) IN ('\\draft', '\\drafts'))"
                .into(),
            None,
        ),
        ThreadFilter::Unread => ("AND t.unread_count > 0".into(), None),
        ThreadFilter::Starred => ("AND t.starred != 0".into(), None),
        ThreadFilter::AllMail => (String::new(), None),
        ThreadFilter::Label(name) => (
            format!(
                "AND EXISTS (SELECT 1 FROM messages m, json_each(COALESCE(m.labels, '[]')) j \
                 WHERE m.thread_id = t.id AND j.value = {label_param})"
            ),
            Some(name.as_str()),
        ),
    }
}

/// Builds a concise ~160-character single-line preview snippet from message text or sanitized HTML.
pub fn make_snippet(text: Option<&str>, html: Option<&str>) -> String {
    let raw = match text.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => t.to_string(),
        None => html.map(html_to_plain_text).unwrap_or_default(),
    };
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    let mut chars = collapsed.chars();
    for ch in chars.by_ref().take(160) {
        out.push(ch);
    }
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

/// Converts user search text into a safe FTS5 query (quoting special chars like `@`, `+`, `-`, `:`).
pub fn sanitize_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .filter_map(|tok| {
            let trimmed = tok.trim();
            if trimmed.is_empty() {
                return None;
            }
            let escaped = trimmed.replace('"', "\"\"");
            Some(format!("\"{escaped}\"*"))
        })
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(uid: u32, thrid: Option<u64>, subject: &str, from: &str, ts: i64, flags: &[&str]) -> FetchedEnvelope {
        FetchedEnvelope {
            uid,
            gmail_msg_id: Some(1000 + uid as u64),
            gmail_thread_id: thrid,
            message_id: Some(format!("<msg-{uid}@example.com>")),
            in_reply_to: None,
            references_hdr: None,
            from_addr: Some(from.to_string()),
            to_addrs: vec!["me@gmail.com".to_string()],
            cc_addrs: vec![],
            bcc_addrs: vec![],
            subject: subject.to_string(),
            sent_at: Some(ts),
            internal_date: Some(ts),
            flags: flags.iter().map(|s| s.to_string()).collect(),
            labels: vec!["\\Inbox".to_string()],
            rfc822_size: Some(512),
        }
    }

    #[test]
    fn migrations_upsert_threading_and_fts_search_work() {
        let mut store = MailStore::open_in_memory().unwrap();
        let acc = store.upsert_account("User@Gmail.com", Some("User")).unwrap();
        assert_eq!(acc.email, "user@gmail.com");

        let mailboxes = store
            .upsert_mailboxes(
                acc.id,
                &[DiscoveredMailbox {
                    raw_name: "[Gmail]/All Mail".into(),
                    display_name: "[Gmail]/All Mail".into(),
                    delimiter: Some("/".into()),
                    role: MailboxRole::All,
                    selectable: true,
                }],
            )
            .unwrap();
        assert_eq!(mailboxes.len(), 1);
        let mb_id = mailboxes[0].id;

        let touched = store
            .upsert_envelopes(
                acc.id,
                mb_id,
                &[
                    env(1, Some(9001), "Quarterly Roadmap", "alice@acme.io", 100, &["\\Seen"]),
                    env(2, Some(9001), "Re: Quarterly Roadmap", "bob@acme.io", 200, &["\\Flagged"]),
                    env(3, Some(9002), "Rust 1.100 Release", "news@rust-lang.org", 300, &[]),
                ],
            )
            .unwrap();
        assert_eq!(touched.len(), 2);

        let threads = store.list_threads(acc.id, 50, 0).unwrap();
        assert_eq!(threads.len(), 2);
        // Most recent first (thrid 9002 at ts=300, then thrid 9001 at ts=200)
        assert_eq!(threads[0].thread.subject, "Rust 1.100 Release");
        assert_eq!(threads[0].thread.unread_count, 1);
        assert_eq!(threads[1].thread.subject, "Quarterly Roadmap");
        assert_eq!(threads[1].message_count, 2);
        assert_eq!(threads[1].thread.unread_count, 1);
        assert!(threads[1].thread.starred);

        // Search by subject and by sender email containing punctuation (`@`, `-`)
        let roadmap_hits = store.search_messages(acc.id, "Roadmap", 10).unwrap();
        assert_eq!(roadmap_hits.len(), 2);

        let sender_hits = store.search_messages(acc.id, "alice@acme.io", 10).unwrap();
        assert_eq!(sender_hits.len(), 1);
        assert_eq!(sender_hits[0].subject, "Quarterly Roadmap");

        // Upsert update refreshes FTS without duplicating rows
        store
            .upsert_envelopes(
                acc.id,
                mb_id,
                &[env(1, Some(9001), "Quarterly Roadmap Updated", "alice@acme.io", 100, &["\\Seen"])],
            )
            .unwrap();
        let updated_hits = store.search_messages(acc.id, "Updated", 10).unwrap();
        assert_eq!(updated_hits.len(), 1);

        // Fallback threading (gmail_thread_id = None) via In-Reply-To / Subject
        let mut fb1 = env(10, None, "Budget Plan", "cfo@acme.io", 400, &[]);
        fb1.message_id = Some("<budget-root@acme.io>".into());
        let mut fb2 = env(11, None, "Re: Budget Plan", "ceo@acme.io", 500, &[]);
        fb2.message_id = Some("<budget-reply@acme.io>".into());
        fb2.in_reply_to = Some("<budget-root@acme.io>".into());
        store.upsert_envelopes(acc.id, mb_id, &[fb1, fb2]).unwrap();
        let all_threads = store.list_threads(acc.id, 50, 0).unwrap();
        assert_eq!(all_threads.len(), 3);
        assert_eq!(all_threads[0].thread.subject, "Budget Plan");
        assert_eq!(all_threads[0].message_count, 2);

        // UIDVALIDITY reset clears stale messages cleanly
        store.reset_mailbox_sync_state(acc.id, mb_id, 42).unwrap();
        assert!(store.list_threads(acc.id, 50, 0).unwrap().is_empty());
        assert!(store.search_messages(acc.id, "Roadmap", 10).unwrap().is_empty());
    }

    #[test]
    fn migration_v2_filters_labels_body_update_and_thread_search_work() {
        // Simulate a v1 database lacking `mailboxes.raw_name` to verify sequential idempotent v2 upgrade.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
             CREATE TABLE accounts (id INTEGER PRIMARY KEY, email TEXT NOT NULL UNIQUE, display_name TEXT, created_at INTEGER NOT NULL);
             CREATE TABLE mailboxes (id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL, name TEXT NOT NULL, delimiter TEXT, role TEXT, uidvalidity INTEGER, uidnext INTEGER, last_synced_at INTEGER, UNIQUE(account_id, name));
             CREATE TABLE threads (id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL, gmail_thread_id INTEGER, subject TEXT, last_message_at INTEGER, unread_count INTEGER NOT NULL DEFAULT 0, starred INTEGER NOT NULL DEFAULT 0, UNIQUE(account_id, gmail_thread_id));
             CREATE TABLE messages (id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL, thread_id INTEGER, mailbox_id INTEGER, uid INTEGER, gmail_msg_id INTEGER, gmail_thread_id INTEGER, message_id TEXT, in_reply_to TEXT, references_hdr TEXT, from_addr TEXT, to_addrs TEXT, cc_addrs TEXT, bcc_addrs TEXT, subject TEXT, sent_at INTEGER, internal_date INTEGER, snippet TEXT, flags TEXT, labels TEXT, has_attachments INTEGER NOT NULL DEFAULT 0, body_fetched INTEGER NOT NULL DEFAULT 0, body_text TEXT, body_html TEXT, raw_path TEXT, UNIQUE(account_id, mailbox_id, uid));
             CREATE VIRTUAL TABLE messages_fts USING fts5(subject, from_addr, to_addrs, body_text, content='messages', content_rowid='id');
             CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN INSERT INTO messages_fts(rowid, subject, from_addr, to_addrs, body_text) VALUES (new.id, COALESCE(new.subject,''), COALESCE(new.from_addr,''), COALESCE(new.to_addrs,''), COALESCE(new.body_text,'')); END;
             CREATE TRIGGER messages_au AFTER UPDATE ON messages BEGIN INSERT INTO messages_fts(messages_fts, rowid, subject, from_addr, to_addrs, body_text) VALUES ('delete', old.id, COALESCE(old.subject,''), COALESCE(old.from_addr,''), COALESCE(old.to_addrs,''), COALESCE(old.body_text,'')); INSERT INTO messages_fts(rowid, subject, from_addr, to_addrs, body_text) VALUES (new.id, COALESCE(new.subject,''), COALESCE(new.from_addr,''), COALESCE(new.to_addrs,''), COALESCE(new.body_text,'')); END;
             CREATE TABLE sync_state (account_id INTEGER NOT NULL, mailbox_id INTEGER NOT NULL, uidvalidity INTEGER, last_uid INTEGER, PRIMARY KEY (account_id, mailbox_id));
             INSERT INTO schema_migrations(version, applied_at) VALUES (1, 100);
             INSERT INTO accounts(id, email, created_at) VALUES (1, 'user@gmail.com', 100);
             INSERT INTO mailboxes(id, account_id, name, role) VALUES (1, 1, 'INBOX', 'inbox');",
        )
        .unwrap();
        let mut store = MailStore::init(conn, false).unwrap();
        store.migrate().unwrap();

        let acc = store.first_account().unwrap().unwrap();
        assert_eq!(acc.email, "user@gmail.com");

        let mbs = store
            .upsert_mailboxes(
                acc.id,
                &[DiscoveredMailbox {
                    raw_name: "Caf&AOk-".into(),
                    display_name: "Café".into(),
                    delimiter: Some("/".into()),
                    role: MailboxRole::Label,
                    selectable: true,
                }],
            )
            .unwrap();
        let cafe_mb = mbs.iter().find(|m| m.name == "Café").unwrap();
        assert_eq!(cafe_mb.raw_name, "Caf&AOk-");

        let all_mb = store
            .upsert_mailboxes(
                acc.id,
                &[DiscoveredMailbox {
                    raw_name: "[Gmail]/All Mail".into(),
                    display_name: "[Gmail]/All Mail".into(),
                    delimiter: Some("/".into()),
                    role: MailboxRole::All,
                    selectable: true,
                }],
            )
            .unwrap()
            .into_iter()
            .find(|m| m.role == MailboxRole::All)
            .unwrap();

        let mut e1 = env(1, Some(5001), "Launch Checklist", "maya@acme.io", 100, &[]);
        e1.labels = vec!["\\Inbox".into(), "Engineering".into()];
        let mut e2 = env(2, Some(5001), "Re: Launch Checklist", "me@gmail.com", 200, &["\\Seen"]);
        e2.labels = vec!["\\Sent".into(), "Engineering".into()];
        let mut e3 = env(3, Some(5002), "Flight Receipt", "ana@airline.jp", 300, &["\\Seen", "\\Flagged"]);
        e3.labels = vec!["\\Starred".into(), "Travel".into()];
        let mut e4 = env(4, Some(5003), "WIP Note", "me@gmail.com", 400, &["\\Seen"]);
        e4.labels = vec!["\\Draft".into()];

        store
            .upsert_envelopes(acc.id, all_mb.id, &[e1, e2, e3, e4])
            .unwrap();

        assert_eq!(store.count_threads(acc.id, &ThreadFilter::AllMail).unwrap(), 3);
        assert_eq!(store.count_threads(acc.id, &ThreadFilter::Inbox).unwrap(), 1);
        assert_eq!(store.count_threads(acc.id, &ThreadFilter::Sent).unwrap(), 1);
        assert_eq!(store.count_threads(acc.id, &ThreadFilter::Drafts).unwrap(), 1);
        assert_eq!(store.count_threads(acc.id, &ThreadFilter::Unread).unwrap(), 1);
        assert_eq!(store.count_threads(acc.id, &ThreadFilter::Starred).unwrap(), 1);
        assert_eq!(
            store
                .count_threads(acc.id, &ThreadFilter::Label("Engineering".into()))
                .unwrap(),
            1
        );

        let user_labels = store.list_user_labels(acc.id).unwrap();
        assert_eq!(
            user_labels,
            vec![("Engineering".to_string(), 1), ("Travel".to_string(), 1)]
        );

        // Lazy body update populates snippet, has_attachments, and FTS body index
        let unfetched = store
            .list_thread_unfetched(
                store
                    .list_threads_filtered(acc.id, &ThreadFilter::Inbox, 10, 0)
                    .unwrap()[0]
                    .thread
                    .id,
            )
            .unwrap();
        assert_eq!(unfetched.len(), 2);

        let updated = store
            .update_message_body(
                acc.id,
                all_mb.id,
                1,
                Some("BodySecretPhrase launch LaunchChecklist ready."),
                Some("<p>BodySecretPhrase</p>"),
                true,
            )
            .unwrap();
        assert!(updated);
        let got = store.get_message_uid_row(acc.id, all_mb.id, 1).unwrap();
        assert!(got.is_some());

        // Add second match inside the same thread (UID 2) to verify thread deduplication & ranking
        store
            .update_message_body(
                acc.id,
                all_mb.id,
                2,
                Some("BodySecretPhrase confirmed"),
                None,
                false,
            )
            .unwrap();

        let hits = store.search_threads(acc.id, "BodySecretPhrase", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].thread.subject, "Launch Checklist");
        assert!(hits[0].has_attachments);
        assert!(hits[0].snippet.contains("BodySecretPhrase"));
    }
}
