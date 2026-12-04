use mail_core::model::{Message, Thread, ThreadSummary};

/// Fixed sidebar destinations and label filters for C2 mock state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarFilter {
    Inbox,
    Unread,
    Starred,
    Sent,
    Drafts,
    AllMail,
    Label(String),
}

impl SidebarFilter {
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

pub const MOCK_LABELS: &[&str] = &["Engineering", "Product", "Receipts", "Travel"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarCounts {
    pub inbox: usize,
    pub unread: usize,
    pub starred: usize,
    pub sent: usize,
    pub drafts: usize,
    pub all_mail: usize,
    pub labels: Vec<(String, usize)>,
}

#[derive(Debug, Clone)]
pub struct MockThread {
    pub summary: ThreadSummary,
    pub messages: Vec<Message>,
    pub in_inbox: bool,
    pub is_sent: bool,
    pub is_draft: bool,
    pub archived: bool,
    pub has_attachments: bool,
    pub time_label: &'static str,
}

impl MockThread {
    pub fn id(&self) -> i64 {
        self.summary.thread.id
    }

    pub fn is_unread(&self) -> bool {
        self.summary.thread.unread_count > 0
    }

    pub fn is_starred(&self) -> bool {
        self.summary.thread.starred
    }

    pub fn primary_sender(&self) -> &str {
        self.summary
            .participants
            .first()
            .map(String::as_str)
            .unwrap_or("Unknown")
    }
}

pub fn thread_matches_filter(thread: &MockThread, filter: &SidebarFilter, query: &str) -> bool {
    let in_view = match filter {
        SidebarFilter::Inbox => thread.in_inbox && !thread.archived,
        SidebarFilter::Unread => thread.is_unread() && !thread.archived,
        SidebarFilter::Starred => thread.is_starred(),
        SidebarFilter::Sent => thread.is_sent,
        SidebarFilter::Drafts => thread.is_draft,
        SidebarFilter::AllMail => !thread.is_draft,
        SidebarFilter::Label(label) => {
            !thread.archived && thread.summary.labels.iter().any(|l| l == label)
        }
    };
    if !in_view {
        return false;
    }

    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let q_lower = q.to_ascii_lowercase();
    thread.summary.thread.subject.to_ascii_lowercase().contains(&q_lower)
        || thread.summary.snippet.to_ascii_lowercase().contains(&q_lower)
        || thread
            .summary
            .participants
            .iter()
            .any(|p| p.to_ascii_lowercase().contains(&q_lower))
        || thread
            .summary
            .labels
            .iter()
            .any(|l| l.to_ascii_lowercase().contains(&q_lower))
}

pub fn filter_thread_ids(
    threads: &[MockThread],
    filter: &SidebarFilter,
    query: &str,
) -> Vec<i64> {
    threads
        .iter()
        .filter(|t| thread_matches_filter(t, filter, query))
        .map(MockThread::id)
        .collect()
}

pub fn compute_counts(threads: &[MockThread]) -> SidebarCounts {
    let mut counts = SidebarCounts {
        inbox: 0,
        unread: 0,
        starred: 0,
        sent: 0,
        drafts: 0,
        all_mail: 0,
        labels: MOCK_LABELS.iter().map(|l| ((*l).to_string(), 0)).collect(),
    };

    for t in threads {
        if t.in_inbox && !t.archived {
            counts.inbox += 1;
        }
        if t.is_unread() && !t.archived {
            counts.unread += 1;
        }
        if t.is_starred() {
            counts.starred += 1;
        }
        if t.is_sent {
            counts.sent += 1;
        }
        if t.is_draft {
            counts.drafts += 1;
        } else {
            counts.all_mail += 1;
        }
        if !t.archived {
            for (label, count) in &mut counts.labels {
                if t.summary.labels.iter().any(|l| l == label) {
                    *count += 1;
                }
            }
        }
    }

    counts
}

struct MockSeed {
    id: i64,
    sender: &'static str,
    email: &'static str,
    participants: &'static [&'static str],
    subject: &'static str,
    snippet: &'static str,
    time_label: &'static str,
    ts: i64,
    unread: bool,
    starred: bool,
    in_inbox: bool,
    is_sent: bool,
    is_draft: bool,
    has_attachments: bool,
    labels: &'static [&'static str],
    html_body: Option<&'static str>,
    text_body: &'static str,
    extra_replies: &'static [(&'static str, &'static str, &'static str, &'static str)],
}

struct MessageSeed<'a> {
    id: i64,
    thread_id: i64,
    from: &'a str,
    subject: &'a str,
    sent_at: i64,
    has_attachments: bool,
    text: &'a str,
    html: Option<&'a str>,
}

fn make_message(msg: MessageSeed<'_>) -> Message {
    Message {
        id: msg.id,
        account_id: 1,
        thread_id: msg.thread_id,
        mailbox_id: 1,
        uid: msg.id as u32,
        gmail_msg_id: Some(9_000_000 + msg.id as u64),
        gmail_thread_id: Some(1_000_000 + msg.thread_id as u64),
        message_id: Some(format!("<msg-{}@sift.mock>", msg.id)),
        in_reply_to: None,
        references_hdr: None,
        from_addr: Some(msg.from.to_string()),
        to_addrs: vec!["sujal@sift.dev".to_string()],
        cc_addrs: Vec::new(),
        bcc_addrs: Vec::new(),
        subject: msg.subject.to_string(),
        sent_at: Some(msg.sent_at),
        internal_date: Some(msg.sent_at),
        snippet: None,
        flags: Vec::new(),
        labels: Vec::new(),
        has_attachments: msg.has_attachments,
        body_fetched: true,
        body_text: Some(msg.text.to_string()),
        body_html: msg.html.map(str::to_string),
        raw_path: None,
    }
}

const NEWSLETTER_HTML: &str = r#"
<html>
  <body>
    <div style="display:none;max-height:0px;overflow:hidden;">
      Hidden preheader text &#847; &#8203;
    </div>
    <script>alert('xss-should-be-stripped')</script>
    <table width="100%" role="presentation">
      <tr><td>
        <img src="https://cdn.example.com/slate-hero.png" alt="Slate Systems #42">
        <h1>Slate Systems #42: Latency Budgets for Local Mail</h1>
        <p>Welcome back. Read the <strong>SQLite FTS5 indexing breakdown</strong> or open <a href="https://example.com/sift-fts">the benchmark notes</a> for query timings.</p>
        <blockquote><p>Keep the common path zero-allocation on the UI thread; render pre-sanitized blocks cleanly.</p></blockquote>
        <ul>
          <li>Sub-millisecond thread lookup on 90-day local cache</li>
          <li>Remote tracking pixels blocked by default until clicked</li>
          <li>Keyboard triage stays local and instant</li>
        </ul>
        <pre>cargo test --workspace</pre>
        <hr>
        <table>
          <thead><tr><th>Operation</th><th>Target</th></tr></thead>
          <tbody>
            <tr><td>Open cached thread</td><td>&lt; 8 ms</td></tr>
            <tr><td>FTS5 prefix search</td><td>&lt; 12 ms</td></tr>
          </tbody>
        </table>
      </td></tr>
    </table>
  </body>
</html>
"#;

const RECEIPT_HTML: &str = r#"
<html>
  <body>
    <h2>Receipt #INV-2026-8841</h2>
    <p>Thanks for your renewal. A copy of your invoice is attached as a PDF.</p>
    <table>
      <thead><tr><th>Plan</th><th>Period</th><th>Amount</th></tr></thead>
      <tbody>
        <tr><td>Cloud Backup &amp; IMAP Archive</td><td>Dec 2026</td><td>$12.00</td></tr>
      </tbody>
    </table>
    <p>Billing portal: <a href="https://example.com/billing">Manage subscription</a></p>
  </body>
</html>
"#;

const FLIGHT_HTML: &str = r#"
<html>
  <body>
    <h2>Flight Confirmation · SFO to HND</h2>
    <p>Booking reference <strong>SF482Q</strong> is confirmed for departure on Friday.</p>
    <ul>
      <li><strong>Outbound:</strong> NH7 · SFO 11:45 AM -> HND 3:35 PM (+1)</li>
      <li><strong>Seat:</strong> 14A (Window)</li>
      <li><strong>Terminal:</strong> International Terminal G</li>
    </ul>
    <p><a href="https://example.com/check-in">View boarding options</a></p>
  </body>
</html>
"#;

pub fn seed_mock_threads() -> Vec<MockThread> {
    let base_ts = 1_764_860_000i64;
    let seeds = [
        MockSeed {
            id: 1,
            sender: "Maya Lin",
            email: "maya@linear.dev",
            participants: &["Maya Lin", "Alex Rivera", "You"],
            subject: "Re: Three-pane Slate shell density & keyboard triage",
            snippet: "I checked the 360px column width against Notion Mail — 1px #EDEDEB hairlines look crisp.",
            time_label: "10:42 AM",
            ts: base_ts,
            unread: true,
            starred: true,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: true,
            labels: &["Engineering", "Product"],
            html_body: None,
            text_body: "Hey,\n\nI checked the 360px thread column against our Notion Mail Slate notes. Keeping #FAFAF9 on the rail and #FFFFFF inside the list + reader gives enough separation with just a 1px #EDEDEB border.\n\nTwo quick requests:\n- Clamp the list pane between 320px and 420px\n- Collapse cleanly below 900px so the window stays usable side-by-side\n\nMaya",
            extra_replies: &[
                ("Alex Rivera <alex@linear.dev>", "Alex Rivera", "Yesterday, 6:18 PM", "Agreed on clamping 320..420px. Also make sure j / k / e / s / u stay scoped out of search and reply inputs so typing never archives by mistake."),
                ("Maya Lin <maya@linear.dev>", "Maya Lin", "10:42 AM", "Just pushed the updated spacing tokens to the design doc. Ready whenever you are for Checkpoint 2."),
            ],
        },
        MockSeed {
            id: 2,
            sender: "Slate Dispatch",
            email: "dispatch@slatesystems.io",
            participants: &["Slate Dispatch"],
            subject: "Slate Systems #42: Latency Budgets for Local Mail",
            snippet: "Welcome back. Read the SQLite FTS5 indexing breakdown and zero-allocation block rendering notes.",
            time_label: "9:15 AM",
            ts: base_ts - 3_600,
            unread: true,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: Some(NEWSLETTER_HTML),
            text_body: "Slate Systems #42: Latency Budgets for Local Mail.",
            extra_replies: &[],
        },
        MockSeed {
            id: 3,
            sender: "ANA Reservations",
            email: "bookings@ana.example.com",
            participants: &["ANA Reservations"],
            subject: "Confirmation SF482Q: San Francisco (SFO) to Tokyo (HND)",
            snippet: "Your booking reference SF482Q is confirmed. International Terminal G opens 3 hours before departure.",
            time_label: "8:04 AM",
            ts: base_ts - 7_200,
            unread: true,
            starred: true,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: true,
            labels: &["Travel"],
            html_body: Some(FLIGHT_HTML),
            text_body: "Flight Confirmation SFO to HND (SF482Q).",
            extra_replies: &[],
        },
        MockSeed {
            id: 4,
            sender: "Stripe Billing",
            email: "billing@stripe.example.com",
            participants: &["Stripe Billing"],
            subject: "Your December invoice (#INV-2026-8841)",
            snippet: "Cloud Backup & IMAP Archive ($12.00) paid on Dec 4. Invoice PDF attached.",
            time_label: "Yesterday",
            ts: base_ts - 86_400,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: true,
            labels: &["Receipts"],
            html_body: Some(RECEIPT_HTML),
            text_body: "Invoice #INV-2026-8841 for $12.00.",
            extra_replies: &[],
        },
        MockSeed {
            id: 5,
            sender: "Devon Brooks",
            email: "devon@rustmail.org",
            participants: &["Devon Brooks", "You"],
            subject: "async-imap raw X-GM-THRID parser edge cases",
            snippet: "Verified UTF-7 folder decoding and NIL ENVELOPE subjects with nested parentheses.",
            time_label: "Yesterday",
            ts: base_ts - 92_000,
            unread: true,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: None,
            text_body: "Hey,\n\nI ran your C1 fixture parser against 400 archived Gmail envelopes. Handling quoted strings with escaped backslashes inside ENVELOPE avoided the off-by-one bug completely.\n\nNext step: hook the persisted store::list_threads query behind C3 once the C2 shell lands.",
            extra_replies: &[
                ("You <sujal@sift.dev>", "You", "Yesterday", "Nice catch on the escaped quotes. Keeping C2 strictly on deterministic mock data first so we can verify layout, focus, and palette speed cleanly."),
            ],
        },
        MockSeed {
            id: 6,
            sender: "Hannah Cho",
            email: "hannah@atelier.design",
            participants: &["Hannah Cho", "Noah Patel"],
            subject: "Draft: Q1 roadmap & local-first sync priorities",
            snippet: "Saving outline for background delta sync, optimistic star/archive, and composer drawer.",
            time_label: "Yesterday",
            ts: base_ts - 110_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: false,
            is_draft: true,
            has_attachments: false,
            labels: &["Product"],
            html_body: None,
            text_body: "Draft outline:\n1. Incremental IDLE / UIDNEXT sync\n2. Optimistic offline action queue\n3. Composer drawer with Ctrl+Enter send",
            extra_replies: &[],
        },
        MockSeed {
            id: 7,
            sender: "GitHub Notifications",
            email: "notifications@github.com",
            participants: &["GitHub Notifications"],
            subject: "[ZeroiJ/sift] C1 checkpoint pushed to main (70edf8e)",
            snippet: "mail-core unit tests green (13 passed): migrations, FTS5 search, raw FETCH parser.",
            time_label: "Dec 3",
            ts: base_ts - 140_000,
            unread: false,
            starred: true,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: None,
            text_body: "Commit 70edf8e pushed to ZeroiJ/sift main.\nSummary: headless IMAP sync into SQLite with FTS5 indexing and CLI verifier.",
            extra_replies: &[],
        },
        MockSeed {
            id: 8,
            sender: "Priya Nair",
            email: "priya@acme-ops.io",
            participants: &["Priya Nair", "You"],
            subject: "Re: Tokyo hotel check-in details",
            snippet: "Late arrival is noted on the reservation — front desk holds rooms past midnight.",
            time_label: "Dec 3",
            ts: base_ts - 170_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: true,
            is_draft: false,
            has_attachments: false,
            labels: &["Travel"],
            html_body: None,
            text_body: "Thanks Priya — confirmed we land around 4 PM local time, so no late check-in issues expected.",
            extra_replies: &[],
        },
        MockSeed {
            id: 9,
            sender: "Cloudflare",
            email: "no-reply@cloudflare.example.com",
            participants: &["Cloudflare"],
            subject: "Monthly DNS & Zero Trust analytics summary",
            snippet: "99.99% uptime across 3 edge zones; 0 blocked certificate renewals this month.",
            time_label: "Dec 2",
            ts: base_ts - 220_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: None,
            text_body: "Monthly summary attached below. All health checks green.",
            extra_replies: &[],
        },
        MockSeed {
            id: 10,
            sender: "Noah Patel",
            email: "noah@atelier.design",
            participants: &["Noah Patel"],
            subject: "Icon weight check for 56px sidebar rail",
            snippet: "1.5px stroke Lucide icons at 16px sit right on 36x36 tiles with 6px radius.",
            time_label: "Dec 2",
            ts: base_ts - 250_000,
            unread: true,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: true,
            labels: &["Product"],
            html_body: None,
            text_body: "Exported the spacing spec: keep active state to #EAF1FD tint with #2F6FEB icon stroke, and avoid heavy drop shadows on static panes.",
            extra_replies: &[],
        },
        MockSeed {
            id: 11,
            sender: "AWS Billing",
            email: "billing@aws.example.com",
            participants: &["AWS Billing"],
            subject: "Invoice available: Account ending 4419 ($4.82)",
            snippet: "S3 Glacier Deep Archive + Route53 hosted zones for November.",
            time_label: "Dec 1",
            ts: base_ts - 310_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: true,
            labels: &["Receipts"],
            html_body: None,
            text_body: "Your November statement total is $4.82. Auto-pay scheduled on Dec 5.",
            extra_replies: &[],
        },
        MockSeed {
            id: 12,
            sender: "Elena Rostova",
            email: "elena@kernel.systems",
            participants: &["Elena Rostova", "Devon Brooks"],
            subject: "Ammonia allowlist audit for inline cid: images",
            snippet: "Confirmed `data:`, `javascript:`, and `vbscript:` remain blocked before any DOM walk.",
            time_label: "Dec 1",
            ts: base_ts - 340_000,
            unread: true,
            starred: true,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: None,
            text_body: "Finished auditing `crates/mail-core/src/sanitize.rs`: stripped hidden preheaders, blocked remote `https://` images unless allowed per-message, and preserved safe `cid:` resolution hooks.",
            extra_replies: &[],
        },
        MockSeed {
            id: 13,
            sender: "You",
            email: "sujal@sift.dev",
            participants: &["You", "Samira Vance"],
            subject: "Re: Feedback on single-binary Windows distribution",
            snippet: "Embedding sift.ico via winres keeps the binary self-contained with zero runtime WebView.",
            time_label: "Nov 30",
            ts: base_ts - 400_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: true,
            is_draft: false,
            has_attachments: false,
            labels: &["Product"],
            html_body: None,
            text_body: "Sent build notes to Samira: single native binary with GPUI D3D11 backend, SQLite compiled in cleanly.",
            extra_replies: &[],
        },
        MockSeed {
            id: 14,
            sender: "JR East Support",
            email: "noreply@jreast.example.jp",
            participants: &["JR East Support"],
            subject: "Narita / Haneda Express IC Pass pickup guide",
            snippet: "Scan your QR voucher at any black IC machine in Terminal 3 arrivals.",
            time_label: "Nov 29",
            ts: base_ts - 460_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Travel"],
            html_body: None,
            text_body: "Keep your passport handy at pickup. Trains run every 15 minutes until 10:45 PM.",
            extra_replies: &[],
        },
        MockSeed {
            id: 15,
            sender: "Fastmail Post",
            email: "post@fastmail.example.com",
            participants: &["Fastmail Post"],
            subject: "Why JMAP and IMAP X-GM-EXT-1 still shape fast clients",
            snippet: "Fetching envelopes and thread IDs up front cuts initial sync memory by 10x.",
            time_label: "Nov 29",
            ts: base_ts - 500_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: None,
            text_body: "Archived article saved for reference on lazy MIME body fetching.",
            extra_replies: &[],
        },
        MockSeed {
            id: 16,
            sender: "Apple Store",
            email: "orders@apple.example.com",
            participants: &["Apple Store"],
            subject: "Your order #W891042 has shipped",
            snippet: "USB-C woven charge cable (2m) delivered via UPS Ground.",
            time_label: "Nov 28",
            ts: base_ts - 580_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Receipts"],
            html_body: None,
            text_body: "Tracking number 1Z999AA10123456784. Estimated delivery Monday by 7:00 PM.",
            extra_replies: &[],
        },
        MockSeed {
            id: 17,
            sender: "Samira Vance",
            email: "samira@foundry.vc",
            participants: &["Samira Vance", "You"],
            subject: "Coffee next Thursday in Soma?",
            snippet: "Would love to see a quick demo of the native Rust mail client before you fly out.",
            time_label: "Nov 28",
            ts: base_ts - 620_000,
            unread: true,
            starred: true,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &[],
            html_body: None,
            text_body: "Let me know if 10:30 AM works near South Park.",
            extra_replies: &[],
        },
        MockSeed {
            id: 18,
            sender: "Draft: Alex Rivera",
            email: "sujal@sift.dev",
            participants: &["You", "Alex Rivera"],
            subject: "Notes on Keyring integration for C7 packaging",
            snippet: "Need to verify Windows Credential Manager target naming under `sift/<email>`.",
            time_label: "Nov 27",
            ts: base_ts - 690_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: false,
            is_draft: true,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: None,
            text_body: "Draft notes for C7:\n- Windows Credential Manager via `keyring` crate\n- Never persist secrets in sqlite or tracing logs",
            extra_replies: &[],
        },
        MockSeed {
            id: 19,
            sender: "Zed Industries",
            email: "team@zed.example.dev",
            participants: &["Zed Industries"],
            subject: "GPUI layout & uniform_list performance tricks",
            snippet: "Wrap scrolling lists inside `.flex_1().min_h_0()` to prevent flex collapse.",
            time_label: "Nov 26",
            ts: base_ts - 770_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Engineering"],
            html_body: None,
            text_body: "Tips from GPUI maintainers: keep virtual list row heights uniform and offload heavy HTML sanitization before entering render.",
            extra_replies: &[],
        },
        MockSeed {
            id: 20,
            sender: "You",
            email: "sujal@sift.dev",
            participants: &["You", "Finance Team"],
            subject: "Expense report — November hardware & test devices",
            snippet: "Submitted receipt bundle totaling $148.40 for reimbursement.",
            time_label: "Nov 25",
            ts: base_ts - 840_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: true,
            is_draft: false,
            has_attachments: true,
            labels: &["Receipts"],
            html_body: None,
            text_body: "Attached receipts for USB-C test cables and domain renewal.",
            extra_replies: &[],
        },
        MockSeed {
            id: 21,
            sender: "Rust Weekly",
            email: "editors@rustweekly.example.org",
            participants: &["Rust Weekly"],
            subject: "Issue #591: Memory-safe IMAP parsers & desktop UI",
            snippet: "Highlights from systems Rust projects moving away from heavyweight web shells.",
            time_label: "Nov 24",
            ts: base_ts - 920_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &[],
            html_body: None,
            text_body: "Featured this week: pure-Rust MIME decoders, ammonia HTML sanitization, and GPU-accelerated text shaping.",
            extra_replies: &[],
        },
        MockSeed {
            id: 22,
            sender: "Figma Billing",
            email: "billing@figma.example.com",
            participants: &["Figma Billing"],
            subject: "Receipt for Professional Plan ($15.00)",
            snippet: "Paid with Visa ending in 1820. Next billing date Dec 23.",
            time_label: "Nov 23",
            ts: base_ts - 990_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: false,
            is_draft: false,
            has_attachments: true,
            labels: &["Receipts", "Product"],
            html_body: None,
            text_body: "Your Figma Professional receipt is enclosed.",
            extra_replies: &[],
        },
        MockSeed {
            id: 23,
            sender: "Marcus Vance",
            email: "marcus@studio-n.co",
            participants: &["Marcus Vance", "You"],
            subject: "Command palette action groupings",
            snippet: "Group Navigation, Message Actions, and View Toggles so Cmd+K stays scannable.",
            time_label: "Nov 22",
            ts: base_ts - 1_050_000,
            unread: false,
            starred: false,
            in_inbox: true,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Product"],
            html_body: None,
            text_body: "Keep the command palette compact (~520px wide), bordered by 1px #EDEDEB with popover shadow only on the floating modal.",
            extra_replies: &[],
        },
        MockSeed {
            id: 24,
            sender: "You",
            email: "sujal@sift.dev",
            participants: &["You", "Maya Lin"],
            subject: "App icon sizing & dark canvas notes",
            snippet: "Updated assets/icons/sift.ico multi-size BMP/PNG entries for Windows taskbar crispness.",
            time_label: "Nov 21",
            ts: base_ts - 1_120_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: true,
            is_draft: false,
            has_attachments: false,
            labels: &["Product"],
            html_body: None,
            text_body: "Rebuilt the ICO with 16/24/32/48/256px layers so the Windows titlebar and taskbar both render sharply.",
            extra_replies: &[],
        },
        MockSeed {
            id: 25,
            sender: "Kagi Search",
            email: "hello@kagi.example.com",
            participants: &["Kagi Search"],
            subject: "Welcome to your annual plan",
            snippet: "Your private search subscription is active with zero ads and custom bangs.",
            time_label: "Nov 20",
            ts: base_ts - 1_200_000,
            unread: false,
            starred: false,
            in_inbox: false,
            is_sent: false,
            is_draft: false,
            has_attachments: false,
            labels: &["Receipts"],
            html_body: None,
            text_body: "Thanks for supporting ad-free search.",
            extra_replies: &[],
        },
    ];

    seeds
        .into_iter()
        .enumerate()
        .map(|(idx, s)| {
            let mut messages = Vec::new();
            let base_msg_id = (s.id * 10) + 1;
            let from = format!("{} <{}>", s.sender, s.email);
            if s.extra_replies.is_empty() {
                messages.push(make_message(MessageSeed {
                    id: base_msg_id,
                    thread_id: s.id,
                    from: &from,
                    subject: s.subject,
                    sent_at: s.ts,
                    has_attachments: s.has_attachments,
                    text: s.text_body,
                    html: s.html_body,
                }));
            } else {
                messages.push(make_message(MessageSeed {
                    id: base_msg_id,
                    thread_id: s.id,
                    from: &from,
                    subject: s.subject,
                    sent_at: s.ts - 7_200,
                    has_attachments: s.has_attachments,
                    text: s.text_body,
                    html: s.html_body,
                }));
                for (r_idx, (from_full, _short, _when, body)) in s.extra_replies.iter().enumerate()
                {
                    messages.push(make_message(MessageSeed {
                        id: base_msg_id + 1 + r_idx as i64,
                        thread_id: s.id,
                        from: from_full,
                        subject: s.subject,
                        sent_at: s.ts - ((s.extra_replies.len() - r_idx) as i64 * 1_800),
                        has_attachments: false,
                        text: body,
                        html: None,
                    }));
                }
            }

            let summary = ThreadSummary {
                thread: Thread {
                    id: s.id,
                    account_id: 1,
                    gmail_thread_id: Some(1_000_000 + s.id as u64),
                    subject: s.subject.to_string(),
                    last_message_at: s.ts - idx as i64,
                    unread_count: u32::from(s.unread),
                    starred: s.starred,
                },
                message_count: messages.len() as u32,
                participants: s.participants.iter().map(|p| (*p).to_string()).collect(),
                snippet: s.snippet.to_string(),
                labels: s.labels.iter().map(|l| (*l).to_string()).collect(),
            };

            MockThread {
                summary,
                messages,
                in_inbox: s.in_inbox,
                is_sent: s.is_sent,
                is_draft: s.is_draft,
                archived: !s.in_inbox && !s.is_sent && !s.is_draft && s.id == 15,
                has_attachments: s.has_attachments,
                time_label: s.time_label,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{MOCK_LABELS, SidebarFilter, compute_counts, filter_thread_ids, seed_mock_threads};

    #[test]
    fn seed_has_25_deterministic_threads_and_varied_states() {
        let threads = seed_mock_threads();
        assert_eq!(threads.len(), 25);
        assert!(threads.iter().any(|t| t.is_unread()));
        assert!(threads.iter().any(|t| t.is_starred()));
        assert!(threads.iter().any(|t| t.has_attachments));
        assert!(threads.iter().any(|t| t.messages.len() > 1));
        assert!(threads.iter().any(|t| t.messages[0].body_html.is_some()));
        assert!(threads.iter().any(|t| t.is_sent));
        assert!(threads.iter().any(|t| t.is_draft));
    }

    #[test]
    fn filter_and_counts_respect_views_labels_and_queries() {
        let threads = seed_mock_threads();
        let counts = compute_counts(&threads);
        assert!(counts.inbox > 10);
        assert!(counts.unread >= 5);
        assert!(counts.starred >= 4);
        assert_eq!(counts.drafts, 2);
        assert_eq!(counts.all_mail, 23);
        assert_eq!(counts.labels.len(), MOCK_LABELS.len());

        let hits = filter_thread_ids(&threads, &SidebarFilter::AllMail, "FTS5");
        assert!(!hits.is_empty());

        let none = filter_thread_ids(&threads, &SidebarFilter::Inbox, "zzz-nonexistent-query");
        assert!(none.is_empty());
    }
}
