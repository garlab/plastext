use super::*;
use gpui::{Modifiers, MouseUpEvent, TestAppContext, VisualTestContext, WindowHandle, size};
use std::time::Duration;

fn open(cx: &mut TestAppContext, path: &Path, text: &str) -> WindowHandle<Workspace> {
    std::fs::write(path, text).unwrap();
    let window = cx.add_window(|window, cx| {
        let mut ws = Workspace::new(None, Arc::default(), window, cx);
        ws.open_with_kind(path.to_owned(), None, OpenKind::Preview, window, cx);
        ws
    });
    VisualTestContext::from_window(window.into(), cx).simulate_resize(size(px(1500.), px(820.)));
    settle(cx);
    window
}

fn settle(cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    cx.refresh().unwrap();
    cx.run_until_parked();
}

fn double_click(cx: &mut TestAppContext, window: WindowHandle<Workspace>, needle: &str, alt: bool) {
    let position = window
        .read_with(cx, |ws, cx| {
            let reader = match &ws.panes[&0].active_tab().unwrap().view {
                TabView::Markdown(view) => view.clone(),
                TabView::Tex(tex) => tex.read(cx).rendered_view(),
                _ => unreachable!(),
            };
            reader.read(cx).point_in_text(needle)
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let modifiers = Modifiers {
        alt,
        ..Default::default()
    };
    visual.simulate_click(position, modifiers);
    visual.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        modifiers,
        ..Default::default()
    });
    visual.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        modifiers,
    });
    visual.run_until_parked();
}

#[gpui::test]
fn double_click_edits_the_clicked_byte_in_markdown_and_tex(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let dir = tempfile::tempdir().unwrap();
    for (ext, text) in [
        ("md", "# Title\n\nCafé **bold** and target here.\n"),
        (
            "tex",
            "\\section{Title}\n\nCafé \\textbf{bold} and target here.\n",
        ),
    ] {
        let path = dir.path().join(format!("main.{ext}"));
        let window = open(cx, &path, text);
        double_click(cx, window, "target", true);
        cx.simulate_keystrokes(window.into(), "cmd-c");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
            "target"
        );
        window
            .read_with(cx, |ws, cx| {
                let tab = ws.panes[&0].active_tab().unwrap();
                assert!(tab.preview);
                assert_eq!(
                    tab.view.session_state(cx).mode,
                    settings::session::ViewMode::Rendered
                );
            })
            .unwrap();
        double_click(cx, window, "target", false);
        window
            .update(cx, |ws, w, cx| {
                let tab = ws.panes[&0].active_tab().unwrap();
                assert!(!tab.preview);
                assert_eq!(
                    tab.view.session_state(cx).mode,
                    settings::session::ViewMode::Source
                );
                assert!(tab.view.focus_handle(cx).is_focused(w));
                assert!(!tab.view.is_dirty(cx));
            })
            .unwrap();
        cx.simulate_keystrokes(window.into(), "x");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        cx.simulate_keystrokes(window.into(), "cmd-shift-v");
        settle(cx);
        // A reused source editor still has the old caret in this paragraph.
        double_click(cx, window, "bold", false);
        cx.simulate_keystrokes(window.into(), "y cmd-s");
        settle(cx);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            text.replace("target", "xtarget").replace("bold", "ybold")
        );
        window.update(cx, |_, w, _| w.remove_window()).unwrap();
    }
}

#[gpui::test]
fn double_click_in_a_split_edits_only_the_clicked_pane_and_maps_includes(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("root.tex");
    let child = dir.path().join("child.tex");
    std::fs::write(&child, "Included paragraph.\n").unwrap();
    let text = "\\section{Title}\n\n\\input{child}\n\nLast paragraph.\n";
    let window = open(cx, &path, text);
    window
        .update(cx, |ws, w, cx| ws.split(Axis::Horizontal, w, cx))
        .unwrap();
    settle(cx);
    double_click(cx, window, "paragraph", false);
    window
        .read_with(cx, |ws, cx| {
            assert_eq!(ws.active_pane, 0);
            let mode = |id| {
                ws.panes[&id]
                    .active_tab()
                    .unwrap()
                    .view
                    .session_state(cx)
                    .mode
            };
            assert_eq!(mode(0), settings::session::ViewMode::Source);
            assert_eq!(mode(1), settings::session::ViewMode::Rendered);
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "x cmd-s");
    settle(cx);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        text.replace("\\input", "x\\input")
    );
    assert_eq!(
        std::fs::read_to_string(&child).unwrap(),
        "Included paragraph.\n"
    );
    window.update(cx, |_, w, _| w.remove_window()).unwrap();
}

#[gpui::test]
fn double_click_respects_read_only_files_and_table_cell_offsets(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("table.md");
    let text = "| One | Two |\n| --- | --- |\n| a | cell target |\n";
    let window = open(cx, &path, text);
    double_click(cx, window, "target", false);
    cx.simulate_keystrokes(window.into(), "x cmd-s");
    settle(cx);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        text.replace("target", "xtarget")
    );
    window.update(cx, |_, w, _| w.remove_window()).unwrap();

    let path = dir.path().join("readonly.md");
    let window = open(cx, &path, text);
    let writable = std::fs::metadata(&path).unwrap().permissions();
    let mut readonly = writable.clone();
    readonly.set_readonly(true);
    std::fs::set_permissions(&path, readonly).unwrap();
    double_click(cx, window, "target", false);
    window
        .read_with(cx, |ws, cx| {
            let tab = ws.panes[&0].active_tab().unwrap();
            let doc = tab.view.editing_document(cx).unwrap();
            assert_eq!(
                tab.view.session_state(cx).mode,
                settings::session::ViewMode::Source
            );
            assert!(!doc.read(cx).is_editing());
            assert!(!doc.read(cx).is_dirty());
            assert!(!doc.read(cx).has_pending_input());
        })
        .unwrap();
    std::fs::set_permissions(&path, writable).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    window.update(cx, |_, w, _| w.remove_window()).unwrap();
}

#[gpui::test]
fn double_click_requires_current_preview_and_maps_inline_math(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preview.md");
    let text = "Before $z+1$ and after.\n";
    let window = open(cx, &path, text);
    window
        .update(cx, |ws, w, cx| ws.split(Axis::Horizontal, w, cx))
        .unwrap();
    settle(cx);
    cx.simulate_keystrokes(window.into(), "cmd-shift-v");
    settle(cx);
    cx.simulate_keystrokes(window.into(), "x");
    // The left pane still displays the old source map during the debounce.
    double_click(cx, window, "after", false);
    window
        .read_with(cx, |ws, cx| {
            let tab = ws.panes[&0].active_tab().unwrap();
            assert_eq!(
                tab.view.session_state(cx).mode,
                settings::session::ViewMode::Rendered
            );
            assert!(
                tab.view
                    .status(cx)
                    .message()
                    .is_some_and(|n| n.contains("out of date"))
            );
        })
        .unwrap();
    settle(cx);
    double_click(cx, window, "z+1", false);
    cx.simulate_keystrokes(window.into(), "y cmd-s");
    settle(cx);
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "xBefore y$z+1$ and after.\n"
    );
    window.update(cx, |_, w, _| w.remove_window()).unwrap();
}
