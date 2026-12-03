use std::ops::Range;

use gpui_kit::base::{
    TextSelectionHandle, TextSelectionRegistration, TextSelectionRun,
};
use gpui_kit::*;
use mail_render::{Block, TextSpan};

/// Slate palette tokens used across Checkpoint 0 reader rendering (§11).
#[allow(dead_code)]
pub mod slate {
    pub const CANVAS: u32 = 0xFAFAF9;
    pub const PANE: u32 = 0xFFFFFF;
    pub const HAIRLINE: u32 = 0xEDEDEB;
    pub const TEXT_PRIMARY: u32 = 0x1F1F1E;
    pub const TEXT_SECONDARY: u32 = 0x6B6B69;
    pub const TEXT_TERTIARY: u32 = 0x9A9A97;
    pub const HOVER: u32 = 0xF3F3F1;
    pub const ACCENT: u32 = 0x2F6FEB;
    pub const ACCENT_TINT: u32 = 0xEAF1FD;
}

/// Flattens `TextSpan` slices into plain text plus non-overlapping highlight styles
/// and clickable link ranges suitable for GPUI `StyledText` / `InteractiveText`.
pub fn build_styled_runs(spans: &[TextSpan]) -> (String, Vec<(Range<usize>, HighlightStyle)>, Vec<(Range<usize>, String)>) {
    let mut text = String::new();
    let mut highlights = Vec::new();
    let mut links = Vec::new();

    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let start = text.len();
        text.push_str(&span.text);
        let end = text.len();
        let range = start..end;

        let mut style = HighlightStyle::default();
        let mut has_style = false;

        if span.bold {
            style.font_weight = Some(FontWeight::SEMIBOLD);
            has_style = true;
        }
        if span.italic {
            style.font_style = Some(FontStyle::Italic);
            has_style = true;
        }
        if span.code {
            style.background_color = Some(rgb(slate::HOVER).into());
            has_style = true;
        }
        if let Some(url) = &span.link {
            style.color = Some(rgb(slate::ACCENT).into());
            style.underline = Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(rgb(slate::ACCENT).into()),
                wavy: false,
            });
            has_style = true;
            links.push((range.clone(), url.clone()));
        }

        if has_style {
            highlights.push((range, style));
        }
    }

    (text, highlights, links)
}

/// Selectable + link-clickable text element backed by GPUI `InteractiveText` and
/// `gpui_base::TextSelectionHandle`.
pub struct SelectableRichText {
    text: SharedString,
    inner: InteractiveText,
    layout: TextLayout,
    selection: TextSelectionHandle,
    document_order: u64,
}

impl SelectableRichText {
    pub fn new(
        id: impl Into<ElementId>,
        spans: &[TextSpan],
        selection: TextSelectionHandle,
        document_order: u64,
    ) -> Self {
        let (raw, highlights, links) = build_styled_runs(spans);
        let shared: SharedString = raw.into();
        let mut styled = StyledText::new(shared.clone());
        if !highlights.is_empty() {
            styled = styled.with_highlights(highlights);
        }
        let layout = styled.layout().clone();

        let link_ranges: Vec<Range<usize>> = links.iter().map(|(r, _)| r.clone()).collect();
        let link_urls: Vec<String> = links.into_iter().map(|(_, u)| u).collect();

        let mut interactive = InteractiveText::new(id, styled);
        if !link_ranges.is_empty() {
            interactive = interactive.on_click(link_ranges, move |ix, _window, cx| {
                if let Some(url) = link_urls.get(ix) {
                    cx.open_url(url);
                }
            });
        }

        Self {
            text: shared,
            inner: interactive,
            layout,
            selection,
            document_order,
        }
    }
}

impl Element for SelectableRichText {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        self.inner.id()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.inner.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = self
            .inner
            .prepaint(id, inspector_id, bounds, state, window, cx);
        self.selection.register(
            TextSelectionRegistration::new(hitbox.clone(), bounds)
                .with_document_order(self.document_order)
                .with_text_bounds(vec![bounds])
                .with_rendered_element(&self.selection, window, cx),
            window,
            cx,
        );
        hitbox
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let projection = self.selection.update_runs(
            &[TextSelectionRun::new(
                self.text.clone(),
                self.layout.clone(),
                bounds,
            )
            .with_document_order(0)],
            cx,
        );

        if let Some(Some(sel)) = projection.ranges().first()
            && sel.start < sel.end
        {
            paint_selection_rects(&self.layout, sel.clone(), bounds, window);
        }

        self.inner
            .paint(id, inspector_id, bounds, state, hitbox, window, cx);
    }
}

fn paint_selection_rects(
    layout: &TextLayout,
    range: Range<usize>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let line_height = layout.line_height();
    if line_height <= Pixels::ZERO {
        return;
    }
    let Some(start_pos) = layout.position_for_index(range.start) else {
        return;
    };
    let Some(end_pos) = layout.position_for_index(range.end) else {
        return;
    };

    let sel_color: Hsla = rgb(slate::ACCENT_TINT).into();

    if (start_pos.y - end_pos.y).abs() < px(1.0) {
        let rect = Bounds::new(
            start_pos,
            size((end_pos.x - start_pos.x).max(px(2.)), line_height),
        );
        window.paint_quad(fill(rect, sel_color));
        return;
    }

    // First line from start_pos.x to right edge
    window.paint_quad(fill(
        Bounds::new(
            start_pos,
            size((bounds.right() - start_pos.x).max(px(2.)), line_height),
        ),
        sel_color,
    ));

    // Middle full lines
    let mut y = start_pos.y + line_height;
    while y + px(1.0) < end_pos.y {
        window.paint_quad(fill(
            Bounds::new(point(bounds.left(), y), size(bounds.size.width, line_height)),
            sel_color,
        ));
        y += line_height;
    }

    // Final line from left edge to end_pos.x
    window.paint_quad(fill(
        Bounds::new(
            point(bounds.left(), end_pos.y),
            size((end_pos.x - bounds.left()).max(px(2.)), line_height),
        ),
        sel_color,
    ));
}

/// Renders a list of neutral `mail_render::Block` nodes into Slate-styled GPUI elements.
pub fn render_blocks(
    blocks: &[Block],
    selections: &mut Vec<TextSelectionHandle>,
    next_id: &mut usize,
    cx: &mut App,
) -> Vec<AnyElement> {
    blocks
        .iter()
        .map(|block| render_block(block, selections, next_id, cx))
        .collect()
}

fn next_selection(
    selections: &mut Vec<TextSelectionHandle>,
    idx: usize,
    cx: &mut App,
) -> TextSelectionHandle {
    while selections.len() <= idx {
        selections.push(TextSelectionHandle::new("", cx));
    }
    selections[idx].clone()
}

fn render_block(
    block: &Block,
    selections: &mut Vec<TextSelectionHandle>,
    next_id: &mut usize,
    cx: &mut App,
) -> AnyElement {
    let idx = *next_id;
    *next_id += 1;

    match block {
        Block::Heading { level, spans } => {
            let sel = next_selection(selections, idx, cx);
            let font_px = match level {
                1 => px(20.),
                2 => px(17.),
                _ => px(15.),
            };
            div()
                .text_size(font_px)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(slate::TEXT_PRIMARY))
                .child(SelectableRichText::new(
                    ("block-heading", idx),
                    spans,
                    sel,
                    idx as u64,
                ))
                .into_any_element()
        }
        Block::Paragraph { spans } => {
            let sel = next_selection(selections, idx, cx);
            div()
                .text_size(px(15.))
                .line_height(px(24.))
                .text_color(rgb(slate::TEXT_PRIMARY))
                .child(SelectableRichText::new(
                    ("block-para", idx),
                    spans,
                    sel,
                    idx as u64,
                ))
                .into_any_element()
        }
        Block::Quote { blocks } => {
            let children = render_blocks(blocks, selections, next_id, cx);
            div()
                .pl_3()
                .border_l_2()
                .border_color(rgb(slate::HAIRLINE))
                .flex()
                .flex_col()
                .gap_2()
                .text_color(rgb(slate::TEXT_SECONDARY))
                .children(children)
                .into_any_element()
        }
        Block::List { ordered, items } => {
            let item_els: Vec<AnyElement> = items
                .iter()
                .enumerate()
                .map(|(item_i, item_blocks)| {
                    let marker = if *ordered {
                        format!("{}.", item_i + 1)
                    } else {
                        "•".to_string()
                    };
                    let inner = render_blocks(item_blocks, selections, next_id, cx);
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .items_start()
                        .child(
                            div()
                                .w(px(18.))
                                .text_size(px(15.))
                                .text_color(rgb(slate::TEXT_SECONDARY))
                                .child(marker),
                        )
                        .child(div().flex_1().flex().flex_col().gap_1().children(inner))
                        .into_any_element()
                })
                .collect();

            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(item_els)
                .into_any_element()
        }
        Block::Code { text } => {
            let sel = next_selection(selections, idx, cx);
            let span = [TextSpan {
                text: text.clone(),
                bold: false,
                italic: false,
                code: false,
                link: None,
            }];
            div()
                .p_3()
                .rounded(px(6.))
                .bg(rgb(slate::CANVAS))
                .border_1()
                .border_color(rgb(slate::HAIRLINE))
                .text_size(px(13.))
                .font_family("Consolas")
                .text_color(rgb(slate::TEXT_PRIMARY))
                .child(SelectableRichText::new(
                    ("block-code", idx),
                    &span,
                    sel,
                    idx as u64,
                ))
                .into_any_element()
        }
        Block::Rule => div()
            .flex_shrink_0()
            .h(px(1.))
            .w_full()
            .bg(rgb(slate::HAIRLINE))
            .my_2()
            .into_any_element(),
        Block::Image { src, alt, blocked } => {
            let label = if *blocked {
                if alt.is_empty() {
                    "Remote image blocked for privacy".to_string()
                } else {
                    format!("Remote image blocked: {alt}")
                }
            } else {
                let s = src.as_deref().unwrap_or("");
                if alt.is_empty() {
                    format!("Image ready: {s}")
                } else {
                    format!("Image ({alt}): {s}")
                }
            };
            div()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .bg(rgb(slate::CANVAS))
                .border_1()
                .border_color(rgb(slate::HAIRLINE))
                .text_size(px(13.))
                .text_color(rgb(slate::TEXT_SECONDARY))
                .child(label)
                .into_any_element()
        }
        Block::Table { rows } => {
            let row_count = rows.len();
            let row_els: Vec<AnyElement> = rows
                .iter()
                .enumerate()
                .map(|(row_ix, row)| {
                    let col_count = row.cells.len();
                    let cell_els: Vec<AnyElement> = row
                        .cells
                        .iter()
                        .enumerate()
                        .map(|(col_ix, cell)| {
                            let inner = render_blocks(&cell.blocks, selections, next_id, cx);
                            let mut cell_div = div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .px_3()
                                .py_2()
                                .children(inner);
                            if col_ix + 1 < col_count {
                                cell_div = cell_div.border_r_1().border_color(rgb(slate::HAIRLINE));
                            }
                            if cell.is_header {
                                cell_div
                                    .bg(rgb(slate::CANVAS))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .into_any_element()
                            } else {
                                cell_div.into_any_element()
                            }
                        })
                        .collect();
                    let mut row_div = div()
                        .w_full()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .children(cell_els);
                    if row_ix + 1 < row_count {
                        row_div = row_div.border_b_1().border_color(rgb(slate::HAIRLINE));
                    }
                    row_div.into_any_element()
                })
                .collect();

            div()
                .w_full()
                .flex_shrink_0()
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(slate::HAIRLINE))
                .overflow_hidden()
                .flex()
                .flex_col()
                .children(row_els)
                .into_any_element()
        }
        Block::Link { text, url } => {
            let open_url = url.clone();
            div()
                .id(("block-link", idx))
                .cursor_pointer()
                .text_size(px(14.))
                .text_color(rgb(slate::ACCENT))
                .hover(|s| s.underline())
                .on_click(move |_, _, cx| cx.open_url(&open_url))
                .child(text.clone())
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::build_styled_runs;
    use mail_render::TextSpan;

    #[test]
    fn build_styled_runs_tracks_byte_offsets_and_links() {
        let spans = vec![
            TextSpan::plain("Visit "),
            TextSpan {
                text: "GPUI Kit".into(),
                bold: true,
                italic: false,
                code: false,
                link: Some("https://gpui-kit.com".into()),
            },
            TextSpan::plain(" now."),
        ];
        let (text, highlights, links) = build_styled_runs(&spans);
        assert_eq!(text, "Visit GPUI Kit now.");
        assert_eq!(highlights.len(), 1);
        assert_eq!(highlights[0].0, 6..14);
        assert_eq!(&text[highlights[0].0.clone()], "GPUI Kit");
        assert_eq!(links, vec![(6..14, "https://gpui-kit.com".to_string())]);
    }
}
