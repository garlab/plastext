use super::*;
use gpui::{ClipboardItem, TestAppContext, VisualTestContext, WindowHandle};

fn open(cx: &mut TestAppContext, root: &Path, files: &[&str]) -> WindowHandle<Workspace> {
    cx.update(crate::init);
    let window = cx
        .add_window(|window, cx| Workspace::new(Some(root.to_owned()), Arc::default(), window, cx));
    VisualTestContext::from_window(window.into(), cx).simulate_resize(size(px(1280.), px(800.)));
    for name in files {
        let path = root.join(name);
        std::fs::write(&path, "original").unwrap();
        window
            .update(cx, |ws, window, cx| ws.open_file(path, None, window, cx))
            .unwrap();
        cx.run_until_parked();
    }
    window
}

fn start_drag(visual: &mut VisualTestContext, from: &'static str, to: Point<Pixels>) {
    let start = visual.debug_bounds(from).unwrap().center();
    visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
    visual.simulate_mouse_move(
        start + point(px(8.), px(0.)),
        MouseButton::Left,
        Default::default(),
    );
    visual.simulate_mouse_move(to, MouseButton::Left, Default::default());
    visual.run_until_parked();
    assert!(visual.update(|_, cx| cx.has_active_drag()));
}

fn drag(visual: &mut VisualTestContext, from: &'static str, to: Point<Pixels>) {
    start_drag(visual, from, to);
    visual.simulate_mouse_up(to, MouseButton::Left, Default::default());
    visual.run_until_parked();
}

#[gpui::test]
fn escape_and_dropping_outside_the_bar_cancel_the_move(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let window = open(cx, dir.path(), &["a.txt", "b.txt"]);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let end = visual.debug_bounds("tab-bar-0").unwrap().center();
    start_drag(&mut visual, "tab-0-0", end);
    visual.simulate_keystrokes("escape");
    assert!(!visual.update(|_, cx| cx.has_active_drag()));
    visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
    let outside = visual.debug_bounds("pane-0").unwrap().center();
    drag(&mut visual, "tab-0-0", outside);
    window
        .update(cx, |ws, _, _| {
            assert_eq!(titles(&ws.panes[&0]), ["a.txt", "b.txt"]);
            assert_eq!(ws.panes[&0].active, Some(1));
        })
        .unwrap();
}

#[gpui::test]
fn dragging_the_last_tab_collapses_its_pane_and_keeps_the_preview(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let window = open(cx, dir.path(), &["a.txt"]);
    let path = dir.path().join("preview.txt");
    std::fs::write(&path, "preview").unwrap();
    window
        .update(cx, |ws, w, cx| {
            ws.split(Axis::Vertical, w, cx);
            ws.open_with_kind(path, None, OpenKind::Preview, w, cx);
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |ws, w, cx| {
            ws.close_tab_now(1, 0, w, cx);
            assert!(ws.panes[&1].tabs[0].preview);
        })
        .unwrap();
    cx.run_until_parked();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let destination = visual.debug_bounds("tab-bar-0").unwrap().center();
    drag(&mut visual, "tab-1-0", destination);
    window
        .update(cx, |ws, _, _| {
            assert_eq!(ws.layout.panes(), [0]);
            assert_eq!(ws.panes.len(), 1);
            assert_eq!(titles(&ws.panes[&0]), ["a.txt", "preview.txt"]);
            assert!(!ws.panes[&0].tabs[1].preview);
        })
        .unwrap();
}

#[gpui::test]
fn dragging_at_a_clipped_edge_scrolls_and_uses_visible_positions(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        "first-long-name.txt",
        "second-long-name.txt",
        "third-long-name.txt",
        "fourth-long-name.txt",
    ];
    let window = open(cx, dir.path(), &files);
    let visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_resize(size(px(640.), px(640.)));
    window
        .update(cx, |ws, w, cx| ws.activate(0, 3, w, cx))
        .unwrap();
    cx.run_until_parked();
    let scroll = window
        .update(cx, |ws, _, _| ws.panes[&0].tab_scroll.clone())
        .unwrap();
    let before = scroll.offset().x;
    assert!(before < px(0.));
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let bar = visual.debug_bounds("tab-bar-0").unwrap();
    let left = point(bar.left() + px(10.), bar.center().y);
    start_drag(&mut visual, "tab-0-3", left);
    for _ in 0..5 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(17));
        cx.run_until_parked();
    }
    assert!(scroll.offset().x > before);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let third = visual.debug_bounds("tab-0-2").unwrap();
    let destination = third.center() - point(px(10.), px(0.));
    assert!(bar.contains(&destination));
    visual.simulate_mouse_move(destination, MouseButton::Left, Default::default());
    visual.simulate_mouse_up(destination, MouseButton::Left, Default::default());
    cx.run_until_parked();
    window
        .update(cx, |ws, _, _| {
            assert_eq!(
                titles(&ws.panes[&0]),
                [files[0], files[1], files[3], files[2]]
            );
        })
        .unwrap();
}

fn titles(pane: &Pane) -> Vec<&str> {
    pane.tabs.iter().map(|t| t.title.as_ref()).collect()
}

#[gpui::test]
fn drag_reorders_in_both_directions_and_preserves_clicks(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let window = open(cx, dir.path(), &["a.txt", "b.txt", "c.txt"]);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let last = visual.debug_bounds("tab-0-2").unwrap();
    let end = last.center() + point(px(8.), px(0.));
    start_drag(&mut visual, "tab-0-0", end);
    let marker = visual.debug_bounds("tab-drag-marker").unwrap();
    let label = visual.debug_bounds("tab-drag-label").unwrap();
    assert!(
        (marker.center().x - last.right()).abs() <= px(1.),
        "{marker:?} {last:?}"
    );
    assert!(
        label.top() >= marker.bottom() && label.size.width > px(44.),
        "{label:?} {marker:?}"
    );
    visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
    visual.run_until_parked();
    window
        .update(cx, |ws, _, cx| {
            assert_eq!(titles(&ws.panes[&0]), ["b.txt", "c.txt", "a.txt"]);
            let session = ws.session_snapshot(cx).unwrap().1;
            assert_eq!(session.panes[0].active, Some(2));
            assert_eq!(session.panes[0].tabs[2].path, dir.path().join("a.txt"));
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let first = visual.debug_bounds("tab-0-0").unwrap();
    drag(
        &mut visual,
        "tab-0-1",
        first.center() - point(px(8.), px(0.)),
    );
    let bar = visual.debug_bounds("tab-bar-0").unwrap();
    drag(&mut visual, "tab-0-0", bar.center());
    visual.simulate_click(first.center(), Default::default());
    visual.run_until_parked();
    window
        .update(cx, |ws, _, _| {
            assert_eq!(titles(&ws.panes[&0]), ["b.txt", "a.txt", "c.txt"]);
            assert_eq!(ws.panes[&0].active, Some(0));
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let close = visual.debug_bounds("close-tab-0-1").unwrap();
    visual.simulate_click(close.center(), Default::default());
    visual.run_until_parked();
    window
        .update(cx, |ws, _, _| {
            assert_eq!(titles(&ws.panes[&0]), ["b.txt", "c.txt"])
        })
        .unwrap();
}

#[gpui::test]
fn moving_between_splits_preserves_dirty_view_and_refuses_duplicates(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let window = open(cx, dir.path(), &["draft.txt", "notes.txt"]);
    cx.simulate_keystrokes(window.into(), "cmd-d");
    window
        .update(cx, |ws, w, cx| ws.activate(0, 0, w, cx))
        .unwrap();
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("unsaved".into())));
    cx.simulate_keystrokes(window.into(), "cmd-v");
    cx.run_until_parked();
    let view = window
        .update(cx, |ws, _, cx| {
            let tab = ws.panes[&0].active_tab().unwrap();
            assert!(tab.view.is_dirty(cx));
            tab.view.to_any().entity_id()
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let destination = visual.debug_bounds("tab-bar-1").unwrap().center();
    drag(&mut visual, "tab-0-0", destination);
    drag(&mut visual, "tab-0-0", destination);
    window
        .update(cx, |ws, w, cx| {
            assert_eq!(ws.active_pane, 1);
            assert_eq!(titles(&ws.panes[&0]), ["notes.txt"]);
            assert_eq!(titles(&ws.panes[&1]), ["notes.txt", "draft.txt"]);
            let tab = ws.panes[&1].active_tab().unwrap();
            assert_eq!(tab.view.to_any().entity_id(), view);
            assert!(tab.view.is_dirty(cx));
            assert!(tab.view.focus_handle(cx).contains_focused(w, cx));
        })
        .unwrap();
    assert!(!cx.has_pending_prompt());
}
