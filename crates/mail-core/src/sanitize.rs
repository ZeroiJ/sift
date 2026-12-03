//! Hostile-HTML sanitization and remote-image policy (§10, §13).

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ammonia::{Builder, UrlRelative};
use url::Url;

use crate::error::MailCoreError;

/// Maximum raw HTML payload accepted for sanitization (2 MiB).
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;

/// Controls how `<img src>` URLs are handled during sanitization.
#[derive(Debug, Clone, Default)]
pub struct SanitizePolicy<'a> {
    /// When `false` (default), remote `http(s)` and protocol-relative image `src`
    /// attributes are stripped.
    pub allow_remote_images: bool,
    /// Optional set of resolved inline Content-IDs (without surrounding `<>` or `cid:`).
    /// When `Some`, only `cid:` images present in this set survive; when `None`,
    /// any `cid:` reference is preserved for downstream resolution.
    pub allowed_cids: Option<&'a HashSet<String>>,
}

/// Output of sanitizing an email HTML body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedHtml {
    /// Safe HTML with dangerous tags, event handlers, and unsafe URL schemes removed.
    pub html: String,
    /// Number of remote `<img>` sources stripped under the active policy.
    pub blocked_remote_images: usize,
}

/// Sanitizes untrusted email HTML using `ammonia` according to §10 and §13.
///
/// Guarantees:
/// - Strips `<script>`, `<iframe>`, `<object>`, `<embed>`, `<applet>`, `<style>`,
///   `<noscript>`, `<template>`, `<svg>`, `<math>`, and their subtrees.
/// - Strips all `on*` event handler attributes and non-whitelisted attributes.
/// - Rejects `javascript:`, `vbscript:`, `data:`, `file:`, and relative URLs.
/// - Strips remote `http(s)` `<img src>` by default while preserving `cid:` references.
/// - Reduces `style` strictly to a safe hidden-element marker (`display:none`) when
///   `display:none`, `visibility:hidden`, or `mso-hide:all` is present so the block
///   renderer can drop preheader/hidden subtrees without retaining arbitrary CSS.
pub fn sanitize_html(raw_html: &str, policy: &SanitizePolicy<'_>) -> Result<SanitizedHtml, MailCoreError> {
    if raw_html.len() > MAX_HTML_BYTES {
        return Err(MailCoreError::HtmlTooLarge {
            actual: raw_html.len(),
            limit: MAX_HTML_BYTES,
        });
    }

    let blocked_count = Arc::new(AtomicUsize::new(0));
    let blocked_ref = Arc::clone(&blocked_count);
    let allow_remote = policy.allow_remote_images;
    let allowed_cids: Option<HashSet<String>> = policy
        .allowed_cids
        .map(|set| set.iter().map(|s| s.to_ascii_lowercase()).collect());

    let mut builder = Builder::default();
    builder
        .add_clean_content_tags([
            "script",
            "style",
            "iframe",
            "object",
            "embed",
            "applet",
            "noscript",
            "template",
            "svg",
            "math",
        ])
        .url_schemes(HashSet::from(["http", "https", "mailto", "cid"]))
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .strip_comments(true)
        .add_generic_attributes(["hidden", "style"])
        .add_tag_attributes("table", ["role"])
        .add_tag_attributes("img", ["data-blocked-image"])
        .attribute_filter(move |element, attribute, value| {
            filter_attribute(
                element,
                attribute,
                value,
                allow_remote,
                allowed_cids.as_ref(),
                &blocked_ref,
            )
        });

    let cleaned = builder.clean(raw_html).to_string();

    Ok(SanitizedHtml {
        html: cleaned,
        blocked_remote_images: blocked_count.load(Ordering::Relaxed),
    })
}

fn filter_attribute<'a>(
    element: &str,
    attribute: &str,
    value: &'a str,
    allow_remote_images: bool,
    allowed_cids: Option<&HashSet<String>>,
    blocked_count: &AtomicUsize,
) -> Option<Cow<'a, str>> {
    if attribute.eq_ignore_ascii_case("style") {
        return is_hidden_inline_style(value).then_some(Cow::Borrowed("display:none"));
    }

    if attribute.eq_ignore_ascii_case("hidden") {
        return Some(Cow::Borrowed(""));
    }

    if element.eq_ignore_ascii_case("table") && attribute.eq_ignore_ascii_case("role") {
        let trimmed = value.trim().to_ascii_lowercase();
        if trimmed == "presentation" || trimmed == "none" {
            return Some(Cow::Owned(trimmed));
        }
        return None;
    }

    if element.eq_ignore_ascii_case("a") && attribute.eq_ignore_ascii_case("href") {
        return is_safe_link_url(value).then_some(Cow::Borrowed(value.trim()));
    }

    if element.eq_ignore_ascii_case("img") && attribute.eq_ignore_ascii_case("src") {
        let trimmed = value.trim();
        if let Some(cid) = parse_cid_url(trimmed) {
            let cid_allowed = match allowed_cids {
                Some(set) => set.contains(&cid.to_ascii_lowercase()),
                None => true,
            };
            return cid_allowed.then_some(Cow::Borrowed(trimmed));
        }
        if is_http_or_https_url(trimmed) {
            if allow_remote_images {
                return Some(Cow::Borrowed(trimmed));
            }
            blocked_count.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        if trimmed.starts_with("//") {
            if !allow_remote_images {
                blocked_count.fetch_add(1, Ordering::Relaxed);
            }
            return None;
        }
        return None;
    }

    // Never trust pre-existing data-blocked-image from raw input.
    if element.eq_ignore_ascii_case("img")
        && attribute.eq_ignore_ascii_case("data-blocked-image")
    {
        return None;
    }

    Some(Cow::Borrowed(value))
}

fn is_hidden_inline_style(style: &str) -> bool {
    let compact: String = style
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    compact.contains("display:none")
        || compact.contains("visibility:hidden")
        || compact.contains("mso-hide:all")
}

fn is_safe_link_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.starts_with("//") {
        return false;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https" | "mailto")
}

fn is_http_or_https_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.starts_with("//") {
        return false;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
}

fn parse_cid_url(raw: &str) -> Option<&str> {
    let prefix = raw.get(..4)?;
    if !prefix.eq_ignore_ascii_case("cid:") {
        return None;
    }
    let cid = raw[4..].trim();
    if cid.is_empty() { None } else { Some(cid) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_corpus_strips_scripts_handlers_and_dangerous_urls() {
        let hostile = r#"
            <div>
              <script>alert(1)</script>
              <iframe src="https://evil.example/frame">inner</iframe>
              <object data="https://evil.example/obj">bad</object>
              <embed src="https://evil.example/emb">
              <svg onload="alert(2)"><script>alert(3)</script></svg>
              <style>body { background: url(https://evil.example/leak); }</style>
              <p onclick="steal()" onmouseover="steal()">Hello</p>
              <a href="javascript:alert(4)">Click JS</a>
              <a href="file:///C:/Windows/win.ini">Local File</a>
              <a href="data:text/html,<script>alert(5)</script>">Data Link</a>
              <a href="cid:badlink">CID Link</a>
              <a href="https://example.com/ok">Good Link</a>
              <img src="data:image/png;base64,AAAA" alt="data-img">
              <img src="file:///C:/secret.png" alt="file-img">
              <img src="//tracker.example/pixel.png" alt="proto-rel">
              <img src="https://tracker.example/pixel.png" alt="remote-img">
              <img src="cid:inline-logo@example" alt="inline-img">
            </div>
        "#;

        let out = sanitize_html(hostile, &SanitizePolicy::default()).expect("sanitize");
        let lower = out.html.to_ascii_lowercase();

        assert!(!lower.contains("<script"));
        assert!(!lower.contains("alert("));
        assert!(!lower.contains("<iframe"));
        assert!(!lower.contains("<object"));
        assert!(!lower.contains("<embed"));
        assert!(!lower.contains("<svg"));
        assert!(!lower.contains("<style"));
        assert!(!lower.contains("onclick"));
        assert!(!lower.contains("onmouseover"));
        assert!(!lower.contains("javascript:"));
        assert!(!lower.contains("file://"));
        assert!(!lower.contains("data:text/html"));
        assert!(!lower.contains("data:image/png"));
        assert!(!lower.contains("tracker.example"));
        assert!(!lower.contains("href=\"cid:"));
        assert!(out.html.contains("https://example.com/ok"));
        assert!(out.html.contains("cid:inline-logo@example"));
        assert_eq!(out.blocked_remote_images, 1);
    }

    #[test]
    fn allows_remote_images_only_when_explicitly_enabled() {
        let html = r#"<p><img src="https://cdn.example.com/hero.png" alt="Hero"></p>"#;

        let blocked = sanitize_html(html, &SanitizePolicy::default()).unwrap();
        assert!(!blocked.html.contains("cdn.example.com"));
        assert_eq!(blocked.blocked_remote_images, 1);

        let allowed = sanitize_html(
            html,
            &SanitizePolicy {
                allow_remote_images: true,
                allowed_cids: None,
            },
        )
        .unwrap();
        assert!(allowed.html.contains("https://cdn.example.com/hero.png"));
        assert_eq!(allowed.blocked_remote_images, 0);
    }

    #[test]
    fn preserves_hidden_marker_while_stripping_arbitrary_css() {
        let html = r#"
            <div style="color:red; background:url(https://evil.example/bg); display: none;">Preheader</div>
            <div style="color:blue; font-size:14px;">Visible</div>
        "#;
        let out = sanitize_html(html, &SanitizePolicy::default()).unwrap();
        assert!(out.html.contains("style=\"display:none\""));
        assert!(!out.html.contains("evil.example"));
        assert!(!out.html.contains("color:blue"));
    }

    #[test]
    fn enforces_max_html_size() {
        let oversized = "a".repeat(MAX_HTML_BYTES + 1);
        let err = sanitize_html(&oversized, &SanitizePolicy::default()).unwrap_err();
        assert!(matches!(err, MailCoreError::HtmlTooLarge { .. }));
    }
}
