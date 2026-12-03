//! Sanitized HTML -> Block tree conversion (§10).

use mail_core::error::MailCoreError;
use mail_core::sanitize::{SanitizePolicy, sanitize_html};
use scraper::{ElementRef, Html, Node};

use crate::blocks::{Block, RenderedDocument, TableCell, TableRow, TextSpan};

const MAX_DOM_DEPTH: usize = 128;

/// Sanitizes `raw_html` via `mail_core::sanitize` and parses it into a `RenderedDocument`.
pub fn html_to_blocks(
    raw_html: &str,
    policy: &SanitizePolicy<'_>,
) -> Result<RenderedDocument, MailCoreError> {
    let sanitized = sanitize_html(raw_html, policy)?;
    let doc = Html::parse_fragment(&sanitized.html);

    let mut blocks = Vec::new();
    let mut inline_buf = Vec::new();
    let root = doc.root_element();
    collect_children(
        &root,
        &mut blocks,
        &mut inline_buf,
        0,
        policy.allow_remote_images,
    );
    flush_inline_paragraph(&mut blocks, &mut inline_buf);

    Ok(RenderedDocument {
        blocks,
        blocked_remote_images: sanitized.blocked_remote_images,
    })
}

#[derive(Debug, Clone, Default)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    code: bool,
    link: Option<String>,
}

fn collect_children(
    parent: &ElementRef<'_>,
    out_blocks: &mut Vec<Block>,
    inline_buf: &mut Vec<TextSpan>,
    depth: usize,
    allow_remote_images: bool,
) {
    if depth >= MAX_DOM_DEPTH {
        return;
    }

    for child in parent.children() {
        match child.value() {
            Node::Text(text) => {
                push_normalized_text(inline_buf, text.as_ref(), &InlineStyle::default());
            }
            Node::Element(_) => {
                let Some(el) = ElementRef::wrap(child) else {
                    continue;
                };
                if is_hidden_element(&el) {
                    continue;
                }
                let tag = el.value().name();
                if is_block_tag(tag) {
                    flush_inline_paragraph(out_blocks, inline_buf);
                    handle_block_element(&el, out_blocks, depth, allow_remote_images);
                } else if tag == "br" {
                    push_br(inline_buf);
                } else if tag == "img" {
                    let img_block = build_image_block(&el, allow_remote_images);
                    if let Some(img) = img_block {
                        flush_inline_paragraph(out_blocks, inline_buf);
                        out_blocks.push(img);
                    }
                } else {
                    let mut spans = Vec::new();
                    collect_inline_element(
                        &el,
                        &InlineStyle::default(),
                        &mut spans,
                        out_blocks,
                        depth + 1,
                        allow_remote_images,
                    );
                    for span in spans {
                        append_span(inline_buf, span);
                    }
                }
            }
            _ => {}
        }
    }
}

fn handle_block_element(
    el: &ElementRef<'_>,
    out_blocks: &mut Vec<Block>,
    depth: usize,
    allow_remote_images: bool,
) {
    if depth >= MAX_DOM_DEPTH {
        return;
    }

    let tag = el.value().name();
    match tag {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = tag[1..].parse::<u8>().unwrap_or(2);
            let mut spans = Vec::new();
            let mut nested_blocks = Vec::new();
            collect_inline_children(
                el,
                &InlineStyle::default(),
                &mut spans,
                &mut nested_blocks,
                depth + 1,
                allow_remote_images,
            );
            trim_spans(&mut spans);
            if !spans.is_empty() {
                out_blocks.push(Block::Heading { level, spans });
            }
            out_blocks.extend(nested_blocks);
        }
        "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "aside"
        | "figure" | "figcaption" | "center" | "details" | "summary" => {
            let mut inline_buf = Vec::new();
            collect_children(
                el,
                out_blocks,
                &mut inline_buf,
                depth + 1,
                allow_remote_images,
            );
            flush_inline_paragraph(out_blocks, &mut inline_buf);
        }
        "blockquote" => {
            let mut inner_blocks = Vec::new();
            let mut inline_buf = Vec::new();
            collect_children(
                el,
                &mut inner_blocks,
                &mut inline_buf,
                depth + 1,
                allow_remote_images,
            );
            flush_inline_paragraph(&mut inner_blocks, &mut inline_buf);
            if !inner_blocks.is_empty() {
                out_blocks.push(Block::Quote {
                    blocks: inner_blocks,
                });
            }
        }
        "ul" | "ol" => {
            let ordered = tag == "ol";
            let mut items = Vec::new();
            for child in el.children() {
                let Some(li) = ElementRef::wrap(child) else {
                    continue;
                };
                if is_hidden_element(&li) || li.value().name() != "li" {
                    continue;
                }
                let mut item_blocks = Vec::new();
                let mut inline_buf = Vec::new();
                collect_children(
                    &li,
                    &mut item_blocks,
                    &mut inline_buf,
                    depth + 2,
                    allow_remote_images,
                );
                flush_inline_paragraph(&mut item_blocks, &mut inline_buf);
                if !item_blocks.is_empty() {
                    items.push(item_blocks);
                }
            }
            if !items.is_empty() {
                out_blocks.push(Block::List { ordered, items });
            }
        }
        "pre" => {
            let raw_text: String = el.text().collect();
            let cleaned = strip_zero_width(&raw_text);
            let trimmed = cleaned.trim_matches('\n').trim_end();
            if !trimmed.is_empty() {
                out_blocks.push(Block::Code {
                    text: trimmed.to_owned(),
                });
            }
        }
        "hr" => {
            out_blocks.push(Block::Rule);
        }
        "table" => {
            parse_table(el, out_blocks, depth + 1, allow_remote_images);
        }
        _ => {
            let mut inline_buf = Vec::new();
            collect_children(
                el,
                out_blocks,
                &mut inline_buf,
                depth + 1,
                allow_remote_images,
            );
            flush_inline_paragraph(out_blocks, &mut inline_buf);
        }
    }
}

fn collect_inline_children(
    parent: &ElementRef<'_>,
    style: &InlineStyle,
    spans: &mut Vec<TextSpan>,
    out_blocks: &mut Vec<Block>,
    depth: usize,
    allow_remote_images: bool,
) {
    if depth >= MAX_DOM_DEPTH {
        return;
    }

    for child in parent.children() {
        match child.value() {
            Node::Text(text) => push_normalized_text(spans, text.as_ref(), style),
            Node::Element(_) => {
                if let Some(el) = ElementRef::wrap(child) {
                    if is_hidden_element(&el) {
                        continue;
                    }
                    collect_inline_element(
                        &el,
                        style,
                        spans,
                        out_blocks,
                        depth + 1,
                        allow_remote_images,
                    );
                }
            }
            _ => {}
        }
    }
}

fn collect_inline_element(
    el: &ElementRef<'_>,
    parent_style: &InlineStyle,
    spans: &mut Vec<TextSpan>,
    out_blocks: &mut Vec<Block>,
    depth: usize,
    allow_remote_images: bool,
) {
    if depth >= MAX_DOM_DEPTH {
        return;
    }

    let tag = el.value().name();
    if tag == "br" {
        push_br(spans);
        return;
    }
    if tag == "img" {
        if let Some(img) = build_image_block(el, allow_remote_images) {
            out_blocks.push(img);
        }
        return;
    }
    if is_block_tag(tag) {
        flush_inline_paragraph(out_blocks, spans);
        handle_block_element(el, out_blocks, depth, allow_remote_images);
        return;
    }

    let mut next_style = parent_style.clone();
    match tag {
        "strong" | "b" => next_style.bold = true,
        "em" | "i" => next_style.italic = true,
        "code" | "kbd" | "samp" | "tt" => next_style.code = true,
        "a" => {
            if let Some(href) = el.value().attr("href") {
                next_style.link = Some(href.to_owned());
            }
        }
        _ => {}
    }

    collect_inline_children(
        el,
        &next_style,
        spans,
        out_blocks,
        depth + 1,
        allow_remote_images,
    );
}

fn build_image_block(el: &ElementRef<'_>, allow_remote_images: bool) -> Option<Block> {
    let src = el.value().attr("src").map(str::trim).filter(|s| !s.is_empty());
    let alt = clean_inline_text(el.value().attr("alt").unwrap_or(""));

    match src {
        Some(url) => {
            if url.to_ascii_lowercase().starts_with("cid:") || allow_remote_images {
                Some(Block::Image {
                    src: Some(url.to_owned()),
                    alt,
                    blocked: false,
                })
            } else {
                Some(Block::Image {
                    src: None,
                    alt,
                    blocked: true,
                })
            }
        }
        None => {
            // Remote src was stripped during sanitization. Keep visible placeholder
            // when alt text exists, or emit blocked marker so UI can reflect it.
            Some(Block::Image {
                src: None,
                alt,
                blocked: true,
            })
        }
    }
}

/// Table heuristic (§10):
/// Treat a table as a real `Block::Table` only if it is not marked `role=presentation|none`,
/// contains no nested tables inside its cells, and either has an explicit header row (`thead`/`th`)
/// or >= 2 consistent rows x >= 2 columns. Otherwise unwrap its contents into `out_blocks`.
/// Rows whose cells are all empty are dropped.
fn parse_table(
    table_el: &ElementRef<'_>,
    out_blocks: &mut Vec<Block>,
    depth: usize,
    allow_remote_images: bool,
) {
    if depth >= MAX_DOM_DEPTH {
        return;
    }

    let is_presentation = matches!(
        table_el.value().attr("role"),
        Some("presentation") | Some("none")
    );

    let mut raw_rows: Vec<(bool, Vec<TableCell>)> = Vec::new();
    let mut has_nested_table = false;
    collect_table_rows(
        table_el,
        false,
        &mut raw_rows,
        &mut has_nested_table,
        depth + 1,
        allow_remote_images,
    );

    // Drop rows whose cells are all empty.
    let non_empty_rows: Vec<(bool, Vec<TableCell>)> = raw_rows
        .into_iter()
        .filter(|(_, cells)| cells.iter().any(|c| !c.blocks.is_empty()))
        .collect();

    if non_empty_rows.is_empty() {
        return;
    }

    let has_explicit_header = non_empty_rows
        .iter()
        .any(|(in_thead, cells)| *in_thead || cells.iter().any(|c| c.is_header));

    let first_cols = non_empty_rows[0].1.len();
    let consistent_multi_col = non_empty_rows.len() >= 2
        && first_cols >= 2
        && non_empty_rows
            .iter()
            .all(|(_, cells)| cells.len() == first_cols);

    let is_real_table = !is_presentation
        && !has_nested_table
        && (has_explicit_header || consistent_multi_col);

    if is_real_table {
        let rows = non_empty_rows
            .into_iter()
            .map(|(_, cells)| TableRow { cells })
            .collect();
        out_blocks.push(Block::Table { rows });
    } else {
        for (_, cells) in non_empty_rows {
            for cell in cells {
                out_blocks.extend(cell.blocks);
            }
        }
    }
}

fn collect_table_rows(
    el: &ElementRef<'_>,
    in_thead: bool,
    out_rows: &mut Vec<(bool, Vec<TableCell>)>,
    has_nested_table: &mut bool,
    depth: usize,
    allow_remote_images: bool,
) {
    if depth >= MAX_DOM_DEPTH {
        return;
    }

    for child in el.children() {
        let Some(child_el) = ElementRef::wrap(child) else {
            continue;
        };
        if is_hidden_element(&child_el) {
            continue;
        }
        match child_el.value().name() {
            "thead" => collect_table_rows(
                &child_el,
                true,
                out_rows,
                has_nested_table,
                depth + 1,
                allow_remote_images,
            ),
            "tbody" | "tfoot" => collect_table_rows(
                &child_el,
                in_thead,
                out_rows,
                has_nested_table,
                depth + 1,
                allow_remote_images,
            ),
            "tr" => {
                let mut cells = Vec::new();
                for td_node in child_el.children() {
                    let Some(cell_el) = ElementRef::wrap(td_node) else {
                        continue;
                    };
                    if is_hidden_element(&cell_el) {
                        continue;
                    }
                    let cname = cell_el.value().name();
                    if cname != "td" && cname != "th" {
                        continue;
                    }
                    let is_header = in_thead || cname == "th";
                    let mut cell_blocks = Vec::new();
                    let mut inline_buf = Vec::new();
                    collect_children(
                        &cell_el,
                        &mut cell_blocks,
                        &mut inline_buf,
                        depth + 2,
                        allow_remote_images,
                    );
                    flush_inline_paragraph(&mut cell_blocks, &mut inline_buf);
                    if cell_blocks
                        .iter()
                        .any(|b| matches!(b, Block::Table { .. }))
                    {
                        *has_nested_table = true;
                    }
                    cells.push(TableCell {
                        is_header,
                        blocks: cell_blocks,
                    });
                }
                out_rows.push((in_thead, cells));
            }
            _ => {}
        }
    }
}

fn flush_inline_paragraph(out_blocks: &mut Vec<Block>, inline_buf: &mut Vec<TextSpan>) {
    trim_spans(inline_buf);
    if inline_buf.is_empty() {
        inline_buf.clear();
        return;
    }
    let spans = std::mem::take(inline_buf);
    if spans.len() == 1
        && let Some(url) = &spans[0].link
    {
        out_blocks.push(Block::Link {
            text: spans[0].text.clone(),
            url: url.clone(),
        });
        return;
    }
    out_blocks.push(Block::Paragraph { spans });
}

fn is_hidden_element(el: &ElementRef<'_>) -> bool {
    if el.value().attr("hidden").is_some() {
        return true;
    }
    if let Some(style) = el.value().attr("style") {
        let compact: String = style
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .flat_map(char::to_lowercase)
            .collect();
        if compact.contains("display:none")
            || compact.contains("visibility:hidden")
            || compact.contains("mso-hide:all")
        {
            return true;
        }
    }
    false
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "center"
            | "dd"
            | "details"
            | "div"
            | "dl"
            | "dt"
            | "figcaption"
            | "figure"
            | "footer"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "ul"
    )
}

fn push_br(spans: &mut Vec<TextSpan>) {
    if let Some(last) = spans.last_mut() {
        if !last.text.ends_with('\n') {
            last.text.push('\n');
        }
    }
}

fn push_normalized_text(spans: &mut Vec<TextSpan>, raw: &str, style: &InlineStyle) {
    let cleaned = clean_inline_text(raw);
    if cleaned.is_empty() {
        return;
    }
    append_span(
        spans,
        TextSpan {
            text: cleaned,
            bold: style.bold,
            italic: style.italic,
            code: style.code,
            link: style.link.clone(),
        },
    );
}

fn append_span(spans: &mut Vec<TextSpan>, mut span: TextSpan) {
    if span.text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.bold == span.bold
            && last.italic == span.italic
            && last.code == span.code
            && last.link == span.link
        {
            if last.text.ends_with(' ') && span.text.starts_with(' ') {
                span.text.remove(0);
            }
            last.text.push_str(&span.text);
            return;
        }
        if last.text.ends_with(' ') && span.text == " " {
            return;
        }
    }
    spans.push(span);
}

fn trim_spans(spans: &mut Vec<TextSpan>) {
    while let Some(first) = spans.first_mut() {
        let trimmed = first.text.trim_start_matches([' ', '\n']).to_owned();
        if trimmed.is_empty() {
            spans.remove(0);
        } else {
            first.text = trimmed;
            break;
        }
    }
    while let Some(last) = spans.last_mut() {
        let trimmed = last.text.trim_end_matches([' ', '\n']).to_owned();
        if trimmed.is_empty() {
            spans.pop();
        } else {
            last.text = trimmed;
            break;
        }
    }
}

/// Drops zero-width preheader padding characters (`U+200B..U+200D`, `U+FEFF`, `U+034F`,
/// `U+00AD`, `U+2060`, etc.).
fn strip_zero_width(input: &str) -> String {
    input.chars().filter(|&c| !is_zero_width_padding(c)).collect()
}

fn is_zero_width_padding(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' // soft hyphen
            | '\u{034F}' // combining grapheme joiner
            | '\u{061C}' // arabic letter mark
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180E}'
            | '\u{200B}' // zero-width space
            | '\u{200C}' // zwnj
            | '\u{200D}' // zwj
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2060}' // word joiner
            | '\u{FEFF}' // zwnbsp / BOM
    )
}

fn is_collapsing_space(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
}

fn clean_inline_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_was_space = false;
    for ch in raw.chars() {
        if is_zero_width_padding(ch) {
            continue;
        }
        if is_collapsing_space(ch) {
            if !last_was_space {
                out.push(' ');
                last_was_space = true;
            }
        } else {
            out.push(ch);
            last_was_space = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_newsletter_unwraps_layout_tables_drops_hidden_and_blocks_images() {
        let newsletter = r#"
        <html>
          <body>
            <div style="display:none;max-height:0px;overflow:hidden;">
              Hidden preheader text that should disappear
              &#847; &#8203; &#65279; &#8199;
            </div>
            <div hidden>Also hidden via attribute</div>
            <p>&zwnj;&nbsp;&#8199;&#8203;&#65279;</p>
            <table width="100%" role="presentation">
              <tr>
                <td>
                  <table width="600">
                    <tr><td></td></tr>
                    <tr>
                      <td>
                        <img src="https://cdn.example.com/banner.png" alt="Weekly Issue 42">
                        <h1>Rust Weekly #42</h1>
                        <p>Read the <strong>full</strong> breakdown at <a href="https://example.com/post">our blog</a>.</p>
                        <blockquote><p>Keep it simple.</p></blockquote>
                        <ul>
                          <li>First item</li>
                          <li>Second item</li>
                        </ul>
                        <pre><code>let x = 1;</code></pre>
                        <hr>
                        <table>
                          <thead>
                            <tr><th>Metric</th><th>Value</th></tr>
                          </thead>
                          <tbody>
                            <tr><td>Build time</td><td>1.2s</td></tr>
                            <tr><td>Binary size</td><td>4.8 MB</td></tr>
                          </tbody>
                        </table>
                        <p><a href="https://example.com/unsubscribe">Unsubscribe</a></p>
                      </td>
                    </tr>
                  </table>
                </td>
              </tr>
            </table>
          </body>
        </html>
        "#;

        let doc = html_to_blocks(newsletter, &SanitizePolicy::default()).unwrap();
        assert_eq!(doc.blocked_remote_images, 1);

        assert_eq!(
            doc.blocks,
            vec![
                Block::Image {
                    src: None,
                    alt: "Weekly Issue 42".into(),
                    blocked: true,
                },
                Block::Heading {
                    level: 1,
                    spans: vec![TextSpan::plain("Rust Weekly #42")],
                },
                Block::Paragraph {
                    spans: vec![
                        TextSpan::plain("Read the "),
                        TextSpan {
                            text: "full".into(),
                            bold: true,
                            italic: false,
                            code: false,
                            link: None,
                        },
                        TextSpan::plain(" breakdown at "),
                        TextSpan {
                            text: "our blog".into(),
                            bold: false,
                            italic: false,
                            code: false,
                            link: Some("https://example.com/post".into()),
                        },
                        TextSpan::plain("."),
                    ],
                },
                Block::Quote {
                    blocks: vec![Block::Paragraph {
                        spans: vec![TextSpan::plain("Keep it simple.")],
                    }],
                },
                Block::List {
                    ordered: false,
                    items: vec![
                        vec![Block::Paragraph {
                            spans: vec![TextSpan::plain("First item")],
                        }],
                        vec![Block::Paragraph {
                            spans: vec![TextSpan::plain("Second item")],
                        }],
                    ],
                },
                Block::Code {
                    text: "let x = 1;".into(),
                },
                Block::Rule,
                Block::Table {
                    rows: vec![
                        TableRow {
                            cells: vec![
                                TableCell {
                                    is_header: true,
                                    blocks: vec![Block::Paragraph {
                                        spans: vec![TextSpan::plain("Metric")],
                                    }],
                                },
                                TableCell {
                                    is_header: true,
                                    blocks: vec![Block::Paragraph {
                                        spans: vec![TextSpan::plain("Value")],
                                    }],
                                },
                            ],
                        },
                        TableRow {
                            cells: vec![
                                TableCell {
                                    is_header: false,
                                    blocks: vec![Block::Paragraph {
                                        spans: vec![TextSpan::plain("Build time")],
                                    }],
                                },
                                TableCell {
                                    is_header: false,
                                    blocks: vec![Block::Paragraph {
                                        spans: vec![TextSpan::plain("1.2s")],
                                    }],
                                },
                            ],
                        },
                        TableRow {
                            cells: vec![
                                TableCell {
                                    is_header: false,
                                    blocks: vec![Block::Paragraph {
                                        spans: vec![TextSpan::plain("Binary size")],
                                    }],
                                },
                                TableCell {
                                    is_header: false,
                                    blocks: vec![Block::Paragraph {
                                        spans: vec![TextSpan::plain("4.8 MB")],
                                    }],
                                },
                            ],
                        },
                    ],
                },
                Block::Link {
                    text: "Unsubscribe".into(),
                    url: "https://example.com/unsubscribe".into(),
                },
            ]
        );
    }

    #[test]
    fn deeply_nested_html_does_not_overflow_stack() {
        let mut html = String::new();
        for _ in 0..300 {
            html.push_str("<div>");
        }
        html.push_str("<p>Deep</p>");
        for _ in 0..300 {
            html.push_str("</div>");
        }
        let doc = html_to_blocks(&html, &SanitizePolicy::default()).unwrap();
        assert!(doc.blocks.is_empty());
    }
}
