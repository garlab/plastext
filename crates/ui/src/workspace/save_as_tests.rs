use super::*;
use crate::tab_view::TabStatus;
use gpui::{ClipboardItem, TestAppContext, WindowHandle};
use plastext_editor::EditingDocument;

fn open(cx: &mut TestAppContext, root: &Path, files: &[&Path]) -> WindowHandle<Workspace> {
    cx.update(crate::init);
    let window = cx.add_window(|window, cx| {
        let mut workspace = Workspace::new(Some(root.to_owned()), Arc::default(), window, cx);
        for file in files {
            workspace.open_file(file.to_path_buf(), None, window, cx);
        }
        workspace
    });
    cx.run_until_parked();
    window
}
fn replace_text(cx: &mut TestAppContext, window: WindowHandle<Workspace>, text: &str) {
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())));
    cx.simulate_keystrokes(window.into(), "cmd-a cmd-v");
}
fn document(cx: &mut TestAppContext, window: WindowHandle<Workspace>) -> Entity<EditingDocument> {
    window
        .update(cx, |workspace, _, cx| {
            workspace.panes[&workspace.active_pane]
                .active_tab()
                .unwrap()
                .view
                .editing_document(cx)
                .unwrap()
        })
        .unwrap()
}
fn save_as(
    cx: &mut TestAppContext,
    window: WindowHandle<Workspace>,
    directory: &Path,
    destination: &Path,
) {
    cx.simulate_keystrokes(window.into(), "cmd-shift-s");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|initial| {
        assert_eq!(initial, directory);
        Some(destination.to_owned())
    });
    cx.run_until_parked();
}
fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[gpui::test]
fn save_as_adopts_the_new_path_in_all_panes_and_leaves_the_original(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("notes.txt");
    let copy = dir.path().join("src/main.rs");
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(&original, "original\n").unwrap();
    let window = open(cx, dir.path(), &[&original]);
    replace_text(cx, window, "fn main() {}\n");
    let doc = document(cx, window);
    cx.simulate_keystrokes(window.into(), "cmd-d");
    save_as(cx, window, dir.path(), &copy);
    assert_eq!(read(&original), "original\n");
    assert_eq!(read(&copy), "fn main() {}\n");
    window
        .update(cx, |workspace, _, cx| {
            let tabs: Vec<_> = workspace.panes.values().flat_map(|p| &p.tabs).collect();
            assert_eq!(tabs.len(), 2);
            for tab in tabs {
                assert_eq!(tab.path, copy);
                assert_eq!(tab.title.as_ref(), "main.rs");
                assert_eq!(tab.view.editing_document(cx).unwrap(), doc);
                assert!(!tab.view.is_dirty(cx));
                match tab.view.status(cx) {
                    TabStatus::Text(status) => assert_eq!(status.language, Some("Rust")),
                    _ => panic!("expected text editor"),
                }
            }
        })
        .unwrap();

    // Undo history survives, and later saves only write the new file.
    cx.simulate_keystrokes(window.into(), "cmd-z cmd-s");
    cx.run_until_parked();
    assert_eq!(read(&copy), "original\n");
    assert_eq!(read(&original), "original\n");
    cx.update(|cx| assert!(!doc.read(cx).is_dirty()));

    // The original reopens as its own document.
    window
        .update(cx, |workspace, window, cx| {
            workspace.open_file(original.clone(), None, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    let reopened = document(cx, window);
    assert_ne!(reopened, doc);
    cx.update(|cx| assert_eq!(reopened.read(cx).path(), original));
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn save_as_refuses_an_open_destination_and_treats_its_own_file_as_save(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&b, "b").unwrap();
    let window = open(cx, dir.path(), &[&b, &a]);
    replace_text(cx, window, "edited");
    let doc = document(cx, window);
    save_as(cx, window, dir.path(), &b);
    cx.update(|cx| {
        let doc = doc.read(cx);
        assert!(doc.notice().unwrap().contains("already open"));
        assert!(doc.is_dirty());
        assert_eq!(doc.path(), a);
    });
    assert_eq!(read(&b), "b");
    save_as(cx, window, dir.path(), &a);
    assert_eq!(read(&a), "edited");
    cx.update(|cx| {
        assert!(!doc.read(cx).is_dirty());
        assert_eq!(doc.read(cx).path(), a);
    });
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn interrupted_save_as_never_redirects_a_later_save(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    std::fs::write(&a, "a").unwrap();
    let window = open(cx, dir.path(), &[&a]);
    replace_text(cx, window, "edited");
    let doc = document(cx, window);
    cx.simulate_keystrokes(window.into(), "cmd-shift-s");
    // A rename or move starts while the Save dialog is open.
    cx.update(|cx| doc.update(cx, |doc, cx| doc.set_file_operation_pending(true, cx)));
    cx.simulate_new_path_selection(|_| Some(b.clone()));
    cx.run_until_parked();
    assert!(!b.exists());
    cx.update(|cx| doc.update(cx, |doc, cx| doc.set_file_operation_pending(false, cx)));
    cx.simulate_keystrokes(window.into(), "cmd-s");
    cx.run_until_parked();
    assert_eq!(read(&a), "edited");
    assert!(!b.exists());
    cx.update(|cx| assert_eq!(doc.read(cx).path(), a));
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn save_as_on_a_draft_starts_in_the_folder_and_cancel_keeps_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let window = open(cx, dir.path(), &[]);
    window
        .update(cx, |workspace, window, _| {
            workspace.focus_handle.focus(window)
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "cmd-n");
    replace_text(cx, window, "draft");
    cx.simulate_keystrokes(window.into(), "cmd-shift-s");
    cx.simulate_new_path_selection(|initial| {
        assert_eq!(initial, dir.path());
        None
    });
    cx.run_until_parked();
    let doc = document(cx, window);
    cx.update(|cx| assert!(doc.read(cx).is_untitled() && doc.read(cx).is_dirty()));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn markdown_preview_save_as_follows_the_new_folder(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("note.md");
    let copy = dir.path().join("docs/guide.md");
    std::fs::create_dir(dir.path().join("docs")).unwrap();
    std::fs::write(&original, "# Original\n").unwrap();
    let window = open(cx, dir.path(), &[&original]);
    cx.simulate_keystrokes(window.into(), "cmd-shift-v");
    replace_text(cx, window, "# Changed\n");
    // Back in the rendered preview, the unsaved document can still Save As.
    cx.simulate_keystrokes(window.into(), "cmd-shift-v");
    save_as(cx, window, dir.path(), &copy);
    assert_eq!(read(&copy), "# Changed\n");
    assert_eq!(read(&original), "# Original\n");
    window
        .update(cx, |workspace, _, cx| {
            let tab = workspace.panes[&workspace.active_pane]
                .active_tab()
                .unwrap();
            let TabView::Markdown(view) = &tab.view else {
                panic!("expected Markdown view");
            };
            assert_eq!(tab.title.as_ref(), "guide.md");
            assert_eq!(view.read(cx).path(), copy);
        })
        .unwrap();
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}

#[gpui::test]
fn tex_save_as_moves_the_shared_build_to_the_new_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("paper.tex");
    let copy = dir.path().join("draft/paper-v2.tex");
    std::fs::create_dir(dir.path().join("draft")).unwrap();
    std::fs::write(&original, "\\section{Original}\n").unwrap();
    let window = open(cx, dir.path(), &[&original]);
    cx.simulate_keystrokes(window.into(), "cmd-shift-v");
    replace_text(cx, window, "\\section{Changed}\n");
    cx.simulate_keystrokes(window.into(), "cmd-d");
    save_as(cx, window, dir.path(), &copy);
    assert_eq!(read(&copy), "\\section{Changed}\n");
    assert_eq!(read(&original), "\\section{Original}\n");
    window
        .update(cx, |workspace, _, cx| {
            let tabs: Vec<_> = workspace.panes.values().flat_map(|p| &p.tabs).collect();
            assert_eq!(tabs.len(), 2);
            for tab in tabs {
                let TabView::Tex(view) = &tab.view else {
                    panic!("expected TeX view");
                };
                assert_eq!(tab.path, copy);
                assert_eq!(view.read(cx).build_root(cx), copy);
                assert_eq!(view.read(cx).rendered_view().read(cx).path(), copy);
            }
        })
        .unwrap();
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
}
