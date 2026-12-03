mod block_view;

use block_view::{render_blocks, slate};
use gpui_kit::base::TextSelectionHandle;
use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;
use mail_core::sanitize::SanitizePolicy;
use mail_render::{RenderedDocument, html_to_blocks};

const SPIKE_NEWSLETTER_HTML: &str = r#"
<html>
  <body>
    <div style="display:none;max-height:0px;overflow:hidden;">
      Hidden preheader text &#847; &#8203; &#65279; &#8199;
    </div>
    <script>alert('xss')</script>
    <p>&zwnj;&nbsp;&#8199;&#8203;&#65279;</p>
    <table width="100%" role="presentation">
      <tr>
        <td>
          <table width="600">
            <tr>
              <td>
                <img src="https://cdn.example.com/newsletter-hero.png" alt="Slate Dispatch #14">
                <h1>Slate Dispatch #14: Fast Native Mail</h1>
                <p>Welcome to this week's digest. Read the <strong>architecture note</strong> or visit <a href="https://gpui-kit.com">GPUI Kit docs</a> for component details.</p>
                <blockquote><p>Treat email HTML as hostile: sanitize first, block remote pixels, and keep links in the system browser.</p></blockquote>
                <ul>
                  <li>Nested layout tables unwrapped cleanly</li>
                  <li>Hidden preheaders and zero-width padding stripped</li>
                  <li>Text remains selectable and links open externally</li>
                </ul>
                <pre>cargo test --workspace</pre>
                <hr>
                <table>
                  <thead>
                    <tr><th>Layer</th><th>Role</th></tr>
                  </thead>
                  <tbody>
                    <tr><td>mail-core</td><td>Sync, SQLite + FTS5, sanitization</td></tr>
                    <tr><td>mail-render</td><td>Neutral Block AST</td></tr>
                    <tr><td>app</td><td>Thin GPUI Slate UI</td></tr>
                  </tbody>
                </table>
                <p><a href="https://example.com/preferences">Manage preferences</a></p>
              </td>
            </tr>
          </table>
        </td>
      </tr>
    </table>
  </body>
</html>
"#;

struct SpikeApp {
    allow_remote_images: bool,
    doc: RenderedDocument,
    selections: Vec<TextSelectionHandle>,
}

impl SpikeApp {
    fn new() -> Self {
        let doc = Self::parse(false);
        Self {
            allow_remote_images: false,
            doc,
            selections: Vec::new(),
        }
    }

    fn parse(allow_remote_images: bool) -> RenderedDocument {
        html_to_blocks(
            SPIKE_NEWSLETTER_HTML,
            &SanitizePolicy {
                allow_remote_images,
                allowed_cids: None,
            },
        )
        .expect("spike newsletter should sanitize and parse")
    }

    fn toggle_images(&mut self, _cx: &mut Context<Self>) {
        self.allow_remote_images = !self.allow_remote_images;
        self.doc = Self::parse(self.allow_remote_images);
        self.selections.clear();
    }
}

impl Render for SpikeApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut next_id = 0usize;
        let rendered_blocks = render_blocks(&self.doc.blocks, &mut self.selections, &mut next_id, cx);

        let image_banner = if self.doc.blocked_remote_images > 0 {
            Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(rgb(slate::ACCENT_TINT))
                    .text_size(px(13.))
                    .text_color(rgb(slate::TEXT_PRIMARY))
                    .child(format!(
                        "{} remote image(s) blocked by default.",
                        self.doc.blocked_remote_images
                    ))
                    .child(
                        Button::new("load-images")
                            .label("Load images")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_images(cx);
                                cx.notify();
                            })),
                    ),
            )
        } else {
            Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(rgb(slate::CANVAS))
                    .border_1()
                    .border_color(rgb(slate::HAIRLINE))
                    .text_size(px(13.))
                    .text_color(rgb(slate::TEXT_SECONDARY))
                    .child("Remote images allowed for this preview.")
                    .child(
                        Button::new("block-images")
                            .label("Block images")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_images(cx);
                                cx.notify();
                            })),
                    ),
            )
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(rgb(slate::CANVAS))
            .p_6()
            .items_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(720.))
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(slate::PANE))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(slate::HAIRLINE))
                    .overflow_hidden()
                    .child(
                        div()
                            .id("spike-reader-pane")
                            .size_full()
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .w_full()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .p_6()
                                    .gap_4()
                                    .child(
                                        div()
                                            .pb_3()
                                            .border_b_1()
                                            .border_color(rgb(slate::HAIRLINE))
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_size(px(20.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(slate::TEXT_PRIMARY))
                                                    .child("Slate Dispatch #14 — Checkpoint 0 Block Renderer"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .text_color(rgb(slate::TEXT_SECONDARY))
                                                    .child("From: dispatch@example.com  ·  To: you@gmail.com"),
                                            ),
                                    )
                                    .children(image_banner)
                                    .children(rendered_blocks),
                            ),
                    ),
            )
    }
}

fn main() {
    tracing_subscriber::fmt::init();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(960.), px(720.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Slate Mail — Checkpoint 0".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| SpikeApp::new()))
            .expect("failed to open GPUI window");
    });
}
