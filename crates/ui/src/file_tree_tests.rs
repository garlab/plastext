use super::*;
use gpui::TestAppContext;
use std::{fs, path::Path};

fn open(cx: &mut TestAppContext, root: &Path) -> Entity<FileTreeView> {
    cx.update(crate::init);
    let tree = cx.update(|cx| {
        let icons = IconThemes::shared(&Default::default(), cx);
        cx.new(|cx| FileTreeView::new(root.to_owned(), TreeOptions::default(), icons, cx))
    });
    cx.run_until_parked();
    tree
}

fn click(cx: &mut TestAppContext, tree: &Entity<FileTreeView>, path: &Path) {
    tree.update(cx, |tree, cx| {
        let index = tree
            .tree
            .rows()
            .iter()
            .position(|row| row.entry.path == path)
            .unwrap();
        tree.click(index, 1, cx);
    });
    cx.run_until_parked();
}

fn paths(cx: &mut TestAppContext, tree: &Entity<FileTreeView>) -> Vec<PathBuf> {
    tree.read_with(cx, |tree, _| {
        tree.tree
            .rows()
            .iter()
            .map(|r| r.entry.path.clone())
            .collect()
    })
}

fn rescan(cx: &mut TestAppContext, tree: &Entity<FileTreeView>) {
    tree.update(cx, |tree, cx| {
        tree.refresh_external(
            &Batch {
                rescan: true,
                ..Batch::default()
            },
            false,
            cx,
        )
    });
    cx.run_until_parked();
}

#[gpui::test]
fn refresh_updates_nested_entries_and_preserves_other_expansions_and_selection(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["a", "b"] {
        fs::create_dir(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("old.txt"), "").unwrap();
    }
    let tree = open(cx, root);
    click(cx, &tree, &root.join("a"));
    click(cx, &tree, &root.join("b"));
    tree.update(cx, |tree, cx| tree.select(Some(root.join("b/old.txt")), cx));
    fs::rename(root.join("a/old.txt"), root.join("a/new.txt")).unwrap();
    fs::write(root.join("a/created.txt"), "").unwrap();
    rescan(cx, &tree);
    assert_eq!(
        paths(cx, &tree),
        ["a", "a/created.txt", "a/new.txt", "b", "b/old.txt"].map(|p| root.join(p))
    );
    tree.read_with(cx, |tree, _| {
        assert_eq!(tree.selected(), Some(root.join("b/old.txt")));
        assert_eq!(
            tree.watched_directories(),
            [root.to_owned(), root.join("a"), root.join("b")]
        );
    });
    fs::remove_file(root.join("b/old.txt")).unwrap();
    rescan(cx, &tree);
    tree.read_with(cx, |tree, _| assert!(tree.selected().is_none()));
}

#[gpui::test]
fn reopening_collapsed_folders_refreshes_cached_descendants(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("a/nested")).unwrap();
    fs::write(root.join("a/nested/old.txt"), "").unwrap();
    let tree = open(cx, root);
    click(cx, &tree, &root.join("a"));
    click(cx, &tree, &root.join("a/nested"));
    click(cx, &tree, &root.join("a"));
    tree.read_with(cx, |tree, _| {
        assert_eq!(tree.watched_directories(), [root.to_owned()])
    });
    fs::rename(root.join("a/nested/old.txt"), root.join("a/nested/new.txt")).unwrap();
    click(cx, &tree, &root.join("a"));
    assert_eq!(
        paths(cx, &tree),
        ["a", "a/nested", "a/nested/new.txt"].map(|p| root.join(p))
    );
}

#[gpui::test]
fn reveal_refreshes_stale_entries_and_yields_to_newer_selections(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tree = open(cx, root);
    let target = root.join("new/nested/target.txt");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, "").unwrap();
    tree.update(cx, |tree, cx| tree.reveal(target.clone(), cx));
    cx.run_until_parked();
    tree.read_with(cx, |tree, _| {
        assert_eq!(tree.selected(), Some(target.clone()))
    });
    click(cx, &tree, &root.join("new"));
    tree.update(cx, |tree, cx| {
        tree.reveal(target, cx);
        assert!(tree.pending_reveal.is_some());
        tree.click(0, 1, cx);
    });
    cx.run_until_parked();
    tree.read_with(cx, |tree, _| {
        assert_eq!(tree.selected(), Some(root.join("new")));
        assert_eq!(tree.watched_directories(), [root.to_owned()]);
        assert!(tree.pending_reveal.is_none());
    });
}

#[gpui::test]
fn saved_expansions_load_only_visible_branches_and_follow_later_clicks(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["a/nested", "b/nested", "closed"] {
        fs::create_dir_all(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("notes.txt"), "").unwrap();
    }
    let tree = open(cx, root);
    for path in ["b", "b/nested", "b", "a", "a/nested"] {
        click(cx, &tree, &root.join(path));
    }
    let saved = tree.read_with(cx, |tree, _| tree.expanded_dirs());
    assert_eq!(saved, ["a", "a/nested", "b/nested"].map(PathBuf::from));
    drop(tree);

    let tree = open(cx, root);
    tree.update(cx, |tree, cx| tree.restore_expanded(saved.clone(), cx));
    cx.run_until_parked();
    tree.read_with(cx, |tree, _| {
        assert_eq!(tree.expanded_dirs(), saved);
        assert_eq!(
            tree.watched_directories(),
            [root.to_owned(), root.join("a"), root.join("a/nested")]
        );
        for path in ["b", "b/nested", "closed"] {
            assert!(!tree.tree.is_loaded(&root.join(path)));
        }
    });
    assert!(paths(cx, &tree).contains(&root.join("a/nested/notes.txt")));
    click(cx, &tree, &root.join("b"));
    assert!(paths(cx, &tree).contains(&root.join("b/nested/notes.txt")));
    tree.update(cx, |tree, _| tree.tree.collapse_all());
    tree.read_with(cx, |tree, _| assert!(tree.expanded_dirs().is_empty()));
}

#[gpui::test]
fn restore_drains_wide_branches_and_respects_collapse_during_loading(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut saved = Vec::new();
    for n in 0..24 {
        let name = format!("dir{n:02}");
        fs::create_dir_all(root.join(&name).join("child")).unwrap();
        saved.push(PathBuf::from(&name));
        saved.push(PathBuf::from(&name).join("child"));
    }
    let tree = open(cx, root);
    tree.update(cx, |tree, cx| {
        tree.restore_expanded(saved, cx);
        tree.refresh_external(&Batch::default(), true, cx);
        assert!(tree.listings.len() < 24);
        tree.click(0, 1, cx);
    });
    cx.run_until_parked();
    tree.read_with(cx, |tree, _| {
        assert!(tree.listings.is_empty());
        assert!(!tree.tree.is_loaded(&root.join("dir00/child")));
        assert!(tree.tree.is_loaded(&root.join("dir23/child")));
        assert_eq!(tree.watched_directories().len(), 1 + 23 * 2);
    });
}

#[gpui::test]
fn metadata_poll_reloads_changed_directories_without_rebuilding_unchanged_rows(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("old.txt"), "").unwrap();
    let tree = open(cx, root);
    let original = tree.read_with(cx, |tree, _| tree.tree.rows()[0].entry.clone());
    tree.update(cx, |tree, cx| {
        tree.refresh_external(&Batch::default(), true, cx)
    });
    cx.run_until_parked();
    tree.read_with(cx, |tree, _| {
        assert!(Arc::ptr_eq(&original, &tree.tree.rows()[0].entry))
    });
    fs::rename(root.join("old.txt"), root.join("new.txt")).unwrap();
    // Force a distinct directory timestamp even on coarse-resolution filesystems.
    let changed = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    fs::File::open(root)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(changed))
        .unwrap();
    tree.update(cx, |tree, cx| {
        tree.refresh_external(&Batch::default(), true, cx)
    });
    cx.run_until_parked();
    assert_eq!(paths(cx, &tree), [root.join("new.txt")]);
}

#[gpui::test]
fn changes_during_a_listing_coalesce_and_keep_the_latest_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("old.txt"), "").unwrap();
    let tree = open(cx, root);
    tree.update(cx, |tree, cx| {
        tree.list(root.to_owned(), cx);
        fs::rename(root.join("old.txt"), root.join("new.txt")).unwrap();
        for _ in 0..10 {
            tree.list(root.to_owned(), cx);
        }
        assert_eq!(tree.listings.len(), 1);
        assert_eq!(tree.relist.len(), 1);
    });
    cx.run_until_parked();
    assert_eq!(paths(cx, &tree), [root.join("new.txt")]);
    tree.read_with(cx, |tree, _| {
        assert!(tree.listings.is_empty());
        assert!(tree.relist.is_empty());
    });
}
