use super::*;
use gpui::{TestAppContext, VisualTestContext, WindowHandle, size};

fn open_document(
    cx: &mut TestAppContext,
    path: PathBuf,
    format: DocumentFormat,
) -> WindowHandle<MarkdownView> {
    let (source, index) = plastext_buffer::open(&path, Default::default()).unwrap();
    let window = cx.add_window(|_, cx| {
        MarkdownView::new_format(
            path,
            source,
            index,
            TextStyle {
                font_family: "Menlo".into(),
                font_size: px(14.),
                line_height: 1.5,
                tab_size: 4,
                sticky_scroll: false,
                max_parse_size: 0,
            },
            Arc::default(),
            format,
            cx,
        )
    });
    cx.run_until_parked();
    window
}

#[gpui::test]
fn long_titles_wrap_inside_the_column_at_different_widths_and_zoom(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let title = "A long document title about integer representations and their distribution across several families";
    cx.update(crate::init);
    for format in [DocumentFormat::Latex, DocumentFormat::Markdown] {
        let path = dir.path().join(if format == DocumentFormat::Latex {
            "main.tex"
        } else {
            "main.md"
        });
        let text = if format == DocumentFormat::Latex {
            format!(
                "\\title{{{title}}}\\date{{}}\\begin{{document}}\\maketitle\n\\section{{Short}}\nBody.\\end{{document}}"
            )
        } else {
            format!("# {title}\n\n## Short\n\nBody.\n")
        };
        std::fs::write(&path, text).unwrap();
        let window = open_document(cx, path, format);
        for width in [900., 480.] {
            VisualTestContext::from_window(window.into(), cx)
                .simulate_resize(size(px(width), px(1000.)));
            for zoom in [0.8, 1., 1.5] {
                window
                    .update(cx, |view, _, cx| view.set_zoom(zoom, px(14. * zoom), cx))
                    .unwrap();
                cx.run_until_parked();
                let mut visual = VisualTestContext::from_window(window.into(), cx);
                let heading = visual.debug_bounds("md-heading-0").unwrap();
                let text = visual.debug_bounds("md-heading-text-0").unwrap();
                let anchor = visual.debug_bounds("md-anchor-0").unwrap();
                assert!(heading.right() <= px(width));
                assert!(
                    text.right() <= heading.right(),
                    "title overflows at width {width}, zoom {zoom}"
                );
                assert!(
                    anchor.right() <= heading.right() + px(1.),
                    "anchor overflows at width {width}, zoom {zoom}"
                );
                assert!(
                    text.size.height > px(30. * zoom * LINE_HEIGHT * 1.5),
                    "title should wrap at width {width}, zoom {zoom}"
                );
                let short_text = visual.debug_bounds("md-heading-text-1").unwrap();
                let short_anchor = visual.debug_bounds("md-anchor-1").unwrap();
                assert!((short_anchor.left() - short_text.right() - px(8. * zoom)).abs() < px(1.));
                assert!(
                    short_anchor.right() < heading.right() - px(32.),
                    "a short heading's anchor should not move to the column edge"
                );
            }
        }
    }
}

#[gpui::test]
fn table_columns_fit_content_and_share_edges_after_resize_and_zoom(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scores.md");
    std::fs::write(&path, "| Rank | Paper | Score | What earns the score, and what would materially raise it |
| ---: | --- | ---: | --- |
| 1 | Trees — growth of 3x+1 trees | 9.5 | Resolves the exponential B/C questions and develops reusable tilted-law machinery. An effective uniform error substantially sharper than o(k) would be a major extension. |
| 2 | Full-map tree growth — A005186 | 9 | Gives an exact growth constant for a classical integer sequence. |
").unwrap();
    cx.update(crate::init);
    let window = open_document(cx, path, DocumentFormat::Markdown);
    for (width, zoom) in [(900., 1.), (480., 1.), (650., 1.5)] {
        VisualTestContext::from_window(window.into(), cx)
            .simulate_resize(size(px(width), px(1400.)));
        window
            .update(cx, |view, _, cx| view.set_zoom(zoom, px(14. * zoom), cx))
            .unwrap();
        cx.run_until_parked();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let header = ["md-cell-0-0", "md-cell-0-1", "md-cell-0-2", "md-cell-0-3"]
            .map(|key| visual.debug_bounds(key).unwrap());
        let [rank, paper, score, notes] = header.map(|b| b.size.width);
        assert!(rank < paper && score < paper && paper < notes);
        assert!(notes > rank + score);
        assert!(header[3].right() <= px(width));
        for row in [
            ["md-cell-1-0", "md-cell-1-1", "md-cell-1-2", "md-cell-1-3"],
            ["md-cell-2-0", "md-cell-2-1", "md-cell-2-2", "md-cell-2-3"],
        ] {
            for (head, key) in header.iter().zip(row) {
                let body = visual.debug_bounds(key).unwrap();
                assert_eq!((body.left(), body.right()), (head.left(), head.right()));
            }
        }
    }
}

#[gpui::test]
fn display_math_keeps_equation_tags_clear_of_the_body(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("equations.tex");
    std::fs::write(
        &path,
        r"\begin{document}
\begin{equation}
\boxed{\quad D_\sigma\in L^s \quad\Longleftrightarrow\quad
\sup_n\|\min(h_n,h_n\circ\sigma)\|_s<\infty
\quad\Longleftrightarrow\quad 0<s<q_*,
\qquad 2.6933<q_*<2.6936.\quad}
\tag{CM2}\label{ap:CM2}
\end{equation}
\begin{equation}a=b\end{equation}
\end{document}",
    )
    .unwrap();
    cx.update(crate::init);
    let window = open_document(cx, path, DocumentFormat::Latex);
    for (width, zoom) in [(900., 1.), (420., 1.5)] {
        VisualTestContext::from_window(window.into(), cx)
            .simulate_resize(size(px(width), px(600.)));
        window
            .update(cx, |view, _, cx| view.set_zoom(zoom, px(14. * zoom), cx))
            .unwrap();
        cx.run_until_parked();
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let column = visual.debug_bounds("md-math-0").unwrap();
        let body = visual.debug_bounds("md-math-body-0").unwrap();
        let tag = visual.debug_bounds("md-math-tag-0").unwrap();
        assert!(tag.left() >= body.right() + px(12. * zoom));
        assert_eq!(body.left(), column.left());
        let short = visual.debug_bounds("md-math-body-1").unwrap();
        let number = visual.debug_bounds("md-math-tag-1").unwrap();
        assert!((short.center().x - column.center().x).abs() <= px(1.));
        assert!((number.right() - column.right()).abs() <= px(1.));
    }
    // The end of a wide equation and its tag must be reachable together.
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let column = visual.debug_bounds("md-math-0").unwrap();
    visual.simulate_event(gpui::ScrollWheelEvent {
        position: column.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(-2000.), px(0.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let body = visual.debug_bounds("md-math-body-0").unwrap();
    let tag = visual.debug_bounds("md-math-tag-0").unwrap();
    assert!(body.right() > column.left() && body.right() < tag.left());
    assert!((tag.right() - column.right()).abs() <= px(1.));
}

#[gpui::test]
fn evicted_and_closed_formulas_release_their_textures(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("math.md");
    let mut text = String::new();
    for i in 0..8 {
        text.push_str(&format!(
            "Let $a_{{{i}}}$, $b^{{{i}}}$, $c_{{{i}}}$ and $d_{{{i}}}$ vary.\n\n$$x_{{{i}}} \\tag{{{i}}}$$\n\n"
        ));
    }
    std::fs::write(&path, text).unwrap();
    cx.update(crate::init);
    let window = open_document(cx, path, DocumentFormat::Markdown);
    VisualTestContext::from_window(window.into(), cx).simulate_resize(size(px(900.), px(1400.)));
    // Every zoom renders all formulas again under new cache keys.
    for step in 0..12 {
        let zoom = 0.8 + step as f32 * 0.05;
        window
            .update(cx, |view, _, cx| view.set_zoom(zoom, px(14. * zoom), cx))
            .unwrap();
        cx.run_until_parked();
    }
    let (textures, cached) = window
        .update(cx, |view, _, _| {
            (
                view.formulas.textures.clone(),
                view.formulas.cached_images(),
            )
        })
        .unwrap();
    let created = textures.cached.load(Ordering::Relaxed);
    let released = textures.released.load(Ordering::Relaxed);
    assert!(created > math::MAX_CACHED, "only {created} formula images");
    assert!(released > 0);
    assert_eq!(released + cached, created);
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(textures.released.load(Ordering::Relaxed), created);
}
