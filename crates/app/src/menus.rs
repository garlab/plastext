//! Native menus dispatch the same actions as keyboard shortcuts, preserving
//! focus, read-only restrictions and Save / Discard / Cancel protections.
use super::{AppSettings, Quit, WindowRequest, create_window, open_window};
use gpui::{
    App, KeyBinding, Menu, MenuItem, OsAction, PathPromptOptions, SystemMenuType, WindowHandle,
    actions,
};
use plastext_cli::Location;
use plastext_editor::actions as edit;
use plastext_ui::{Workspace, actions as ui};
use std::path::PathBuf;

actions!(
    application,
    [
        NewWindow,
        About,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        ZoomWindow,
        FullScreen,
        Documentation,
        ReportIssue
    ]
);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-,", edit::OpenSettings, None),
        KeyBinding::new("cmd-shift-n", NewWindow, None),
        KeyBinding::new("cmd-o", ui::OpenFile, None),
        KeyBinding::new("cmd-alt-o", ui::OpenFolder, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", FullScreen, None),
    ]);
    cx.on_action(|_: &NewWindow, cx| {
        if cx.has_global::<AppSettings>() {
            create_window(
                WindowRequest {
                    root: None,
                    files: Vec::new(),
                },
                None,
                None,
                cx,
            );
        }
    });
    cx.on_action(|_: &ui::OpenFile, cx| prompt_paths(false, cx));
    cx.on_action(|_: &ui::OpenFolder, cx| prompt_paths(true, cx));
    cx.on_action(|action: &ui::OpenRecentFolder, cx| open_folder(action.path.clone(), cx));
    cx.on_action(|_: &ui::ClearRecentFolders, cx| super::recents::clear(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| {
        if let Some(window) = cx.active_window() {
            window
                .update(cx, |_, window, _| window.minimize_window())
                .ok();
        }
    });
    cx.on_action(|_: &ZoomWindow, cx| {
        if let Some(window) = cx.active_window() {
            window.update(cx, |_, window, _| window.zoom_window()).ok();
        }
    });
    cx.on_action(|_: &FullScreen, cx| {
        if let Some(window) = cx.active_window() {
            window
                .update(cx, |_, window, _| window.toggle_fullscreen())
                .ok();
        }
    });
    cx.on_action(|_: &About, cx| {
        if let Some(window) = cx.active_window() {
            window
                .update(cx, |_, window, cx| {
                    drop(window.prompt(
                        gpui::PromptLevel::Info,
                        "Plastext",
                        Some(concat!(
                            "Version ",
                            env!("CARGO_PKG_VERSION"),
                            "\nA native viewer and light editor for code, Markdown and assets."
                        )),
                        &["OK"],
                        cx,
                    ));
                })
                .ok();
        }
    });
    cx.on_action(|_: &Documentation, cx| cx.open_url("https://github.com/garlab/plastext#readme"));
    cx.on_action(|_: &ReportIssue, cx| cx.open_url("https://github.com/garlab/plastext/issues"));
    cx.set_menus(menus());
    #[cfg(all(target_os = "macos", not(test)))]
    {
        let app = cx.to_async();
        if let Err(error) = plastext_platform::menus::install(move || {
            app.update(|cx| {
                cx.active_window()
                    .and_then(|window| {
                        window
                            .update(cx, |_, window, cx| {
                                plastext_editor::focused_word_wrap(window, cx)
                            })
                            .ok()
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false)
        }) {
            eprintln!("Couldn't configure native menus: {error}");
        }
    }
}

fn menus() -> Vec<Menu> {
    vec![
        Menu {
            name: "plastext".into(),
            items: vec![
                MenuItem::action("About Plastext", About),
                MenuItem::action("Settings…", edit::OpenSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide Plastext", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Plastext", Quit),
            ],
        },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("New File…", ui::NewFile),
                MenuItem::action("New Window", NewWindow),
                MenuItem::separator(),
                MenuItem::action("Open File…", ui::OpenFile),
                MenuItem::action("Open Folder…", ui::OpenFolder),
                MenuItem::separator(),
                MenuItem::action("Save", edit::Save),
                MenuItem::action("Save As…", edit::SaveAs),
                MenuItem::separator(),
                MenuItem::action("Close Tab", ui::CloseTab),
                MenuItem::action("Close Window", ui::CloseWindow),
            ],
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Undo", edit::Undo, OsAction::Undo),
                MenuItem::os_action("Redo", edit::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", edit::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", edit::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", edit::Paste, OsAction::Paste),
                MenuItem::os_action("Select All", edit::SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Find…", edit::Find),
                MenuItem::action("Replace…", edit::Replace),
                MenuItem::action("Find Next", edit::FindNext),
                MenuItem::action("Find Previous", edit::FindPrevious),
                MenuItem::action("Find in Files…", ui::SearchProject),
                MenuItem::separator(),
                MenuItem::submenu(Menu {
                    name: "Selection".into(),
                    items: vec![
                        MenuItem::action("Add Next Occurrence", edit::AddNextOccurrence),
                        MenuItem::action("Select All Occurrences", edit::SelectAllOccurrences),
                        MenuItem::action("Add Cursor Above", edit::AddCursorAbove),
                        MenuItem::action("Add Cursor Below", edit::AddCursorBelow),
                    ],
                }),
                MenuItem::submenu(Menu {
                    name: "Lines".into(),
                    items: vec![
                        MenuItem::action("Indent", edit::Indent),
                        MenuItem::action("Outdent", edit::Outdent),
                        MenuItem::action("Toggle Comment", edit::ToggleComment),
                        MenuItem::action("Move Line Up", edit::MoveLineUp),
                        MenuItem::action("Move Line Down", edit::MoveLineDown),
                        MenuItem::action("Duplicate Line Up", edit::DuplicateLineUp),
                        MenuItem::action("Duplicate Line Down", edit::DuplicateLineDown),
                    ],
                }),
                MenuItem::submenu(Menu {
                    name: "Save with Encoding".into(),
                    items: [
                        ("UTF-8", "utf-8", false),
                        ("UTF-8 with BOM", "utf-8", true),
                        ("UTF-16 LE", "utf-16le", true),
                        ("UTF-16 BE", "utf-16be", true),
                        ("Windows-1252", "windows-1252", false),
                        ("Shift JIS", "shift_jis", false),
                    ]
                    .into_iter()
                    .map(|(title, label, bom)| {
                        MenuItem::action(
                            title,
                            edit::SetEncoding {
                                label: label.into(),
                                bom,
                            },
                        )
                    })
                    .collect(),
                }),
                MenuItem::submenu(Menu {
                    name: "Reopen with Encoding".into(),
                    items: [
                        ("Auto Detect", "auto"),
                        ("UTF-8", "utf-8"),
                        ("UTF-16 LE", "utf-16le"),
                        ("UTF-16 BE", "utf-16be"),
                        ("Windows-1252", "windows-1252"),
                        ("Shift JIS", "shift_jis"),
                    ]
                    .into_iter()
                    .map(|(title, label)| {
                        MenuItem::action(
                            title,
                            edit::ReopenEncoding {
                                label: label.into(),
                            },
                        )
                    })
                    .collect(),
                }),
                MenuItem::submenu(Menu {
                    name: "Line Endings".into(),
                    items: [
                        ("Preserve Existing", "preserve"),
                        ("LF", "lf"),
                        ("CRLF", "crlf"),
                        ("CR", "cr"),
                    ]
                    .into_iter()
                    .map(|(title, ending)| {
                        MenuItem::action(
                            title,
                            edit::SetLineEnding {
                                ending: ending.into(),
                            },
                        )
                    })
                    .collect(),
                }),
                MenuItem::separator(),
                MenuItem::action("Emoji & Symbols", edit::ShowCharacterPalette),
            ],
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Command Palette…", ui::OpenCommandPalette),
                MenuItem::action("Show Files", ui::ShowFiles),
                MenuItem::action("Toggle Outline", ui::ToggleOutline),
                MenuItem::action("Switch Source / Preview", ui::TogglePreview),
                MenuItem::action("Word Wrap", edit::ToggleWordWrap),
                MenuItem::action("Show Whitespace", edit::ToggleWhitespace),
                MenuItem::separator(),
                MenuItem::action("Zoom In", ui::ZoomIn),
                MenuItem::action("Zoom Out", ui::ZoomOut),
                MenuItem::action("Actual Size", ui::ResetZoom),
                MenuItem::separator(),
                MenuItem::action("Split Right", ui::SplitRight),
                MenuItem::action("Split Down", ui::SplitDown),
                MenuItem::action("Synchronize Scrolling", ui::ToggleScrollSync),
                MenuItem::separator(),
                MenuItem::action("File Icon Theme…", ui::FileIconTheme),
                MenuItem::action("Import Icon Theme…", ui::ImportIconTheme),
            ],
        },
        Menu {
            name: "Go".into(),
            items: vec![
                MenuItem::action("Back", ui::GoBack),
                MenuItem::action("Forward", ui::GoForward),
                MenuItem::separator(),
                MenuItem::action("Go to File…", ui::OpenQuickOpen),
                MenuItem::action("Go to Line…", ui::GoToLine),
                MenuItem::action("Go to Matching Bracket", edit::JumpToBracket),
                MenuItem::action("Go to Symbol…", ui::GoToSymbol),
            ],
        },
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", ZoomWindow),
                MenuItem::action("Toggle Full Screen", FullScreen),
            ],
        },
        Menu {
            name: "Help".into(),
            items: vec![
                MenuItem::action("Plastext Documentation", Documentation),
                MenuItem::action("Report an Issue…", ReportIssue),
            ],
        },
    ]
}

fn prompt_paths(folders: bool, cx: &mut App) {
    let target = cx
        .active_window()
        .and_then(|window| window.downcast::<Workspace>());
    let selection = cx.prompt_for_paths(PathPromptOptions {
        files: !folders,
        directories: folders,
        multiple: !folders,
        prompt: Some(if folders { "Open Folder" } else { "Open File" }.into()),
    });
    cx.spawn(async move |cx| match selection.await {
        Ok(Ok(Some(paths))) => {
            cx.update(|cx| {
                if folders {
                    for root in paths {
                        open_folder(root, cx);
                    }
                } else {
                    open_files(paths, target, cx);
                }
            })
            .ok();
        }
        Ok(Err(error)) => {
            if let Some(target) = target {
                target
                    .update(cx, |workspace, _, cx| {
                        workspace.show_notice(format!("Couldn't open the file picker: {error}"), cx)
                    })
                    .ok();
            }
        }
        _ => {}
    })
    .detach();
}

fn open_folder(path: PathBuf, cx: &mut App) {
    let target = cx
        .active_window()
        .and_then(|window| window.downcast::<Workspace>());
    let check = cx.background_executor().spawn(async move {
        let root = std::fs::canonicalize(&path)?;
        if !root.is_dir() {
            return Err(std::io::Error::other("the folder no longer exists"));
        }
        Ok::<_, std::io::Error>(root)
    });
    cx.spawn(async move |cx| match check.await {
        Ok(root) => {
            cx.update(|cx| {
                super::open_window_in(
                    WindowRequest {
                        root: Some(root),
                        files: Vec::new(),
                    },
                    None,
                    target,
                    cx,
                )
            })
            .ok();
        }
        Err(error) => {
            if let Some(target) = target {
                target
                    .update(cx, |workspace, _, cx| {
                        workspace.show_notice(format!("Couldn't open folder: {error}"), cx)
                    })
                    .ok();
            }
        }
    })
    .detach();
}

fn open_files(paths: Vec<PathBuf>, target: Option<WindowHandle<Workspace>>, cx: &mut App) {
    if paths.is_empty() {
        return;
    }
    if let Some(target) = target
        && target
            .update(cx, |workspace, window, cx| {
                for path in &paths {
                    workspace.open_file(path.clone(), None, window, cx);
                }
                window.activate_window();
            })
            .is_ok()
    {
        return;
    }
    open_window(
        WindowRequest {
            root: paths[0].parent().map(ToOwned::to_owned),
            files: paths
                .into_iter()
                .map(|path| Location {
                    path,
                    line: None,
                    column: None,
                })
                .collect(),
        },
        None,
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Action, TestAppContext};
    use std::sync::Arc;

    fn action(menu: &str, label: &str) -> Box<dyn Action> {
        menus()
            .into_iter()
            .find(|m| m.name == menu)
            .unwrap()
            .items
            .into_iter()
            .find_map(|item| match item {
                MenuItem::Action { name, action, .. } if name == label => Some(action),
                _ => None,
            })
            .unwrap()
    }

    #[gpui::test]
    fn opening_a_folder_reuses_welcome_but_never_a_pending_file(cx: &mut TestAppContext) {
        let project = tempfile::tempdir().unwrap();
        let project_path = project.path().canonicalize().unwrap();
        cx.update(|cx| {
            plastext_ui::init(cx);
            init(cx);
            cx.set_global(AppSettings(Arc::default()));
        });
        let welcome = cx.add_window(|window, cx| Workspace::new(None, Arc::default(), window, cx));
        cx.run_until_parked();
        cx.update(|cx| open_folder(project.path().to_owned(), cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 1);
        assert_eq!(
            welcome
                .read_with(cx, |workspace, _| workspace.root().map(ToOwned::to_owned))
                .unwrap(),
            Some(project_path)
        );

        let file = project.path().join("note.txt");
        std::fs::write(&file, "keep this file\n").unwrap();
        let other = tempfile::tempdir().unwrap();
        let welcome = cx.add_window(|window, cx| Workspace::new(None, Arc::default(), window, cx));
        cx.update(|cx| {
            open_files(vec![file.clone()], Some(welcome), cx);
            open_window(
                WindowRequest {
                    root: Some(other.path().to_owned()),
                    files: Vec::new(),
                },
                None,
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 3);
        welcome
            .read_with(cx, |workspace, cx| {
                assert!(workspace.root().is_none());
                assert!(!workspace.is_welcome());
                assert!(
                    plastext_editor::EditingDocument::all(cx)
                        .iter()
                        .any(|doc| doc.read(cx).path() == file)
                );
            })
            .unwrap();
    }

    #[gpui::test]
    fn opening_a_folder_restores_once_and_explicit_files_extend_the_session(
        cx: &mut TestAppContext,
    ) {
        use plastext_settings::session::{
            Session, SessionLayout, SessionPane, SessionTab, Sessions, ViewState,
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let storage = root.join("state/sessions.json");
        let saved = root.join("saved.txt");
        let explicit = root.join("explicit.txt");
        std::fs::create_dir_all(root.join("src/nested")).unwrap();
        std::fs::write(&saved, "Saved tab\n").unwrap();
        std::fs::write(&explicit, "Explicit tab\n").unwrap();
        Sessions::save(
            &storage,
            vec![(
                root.clone(),
                Session {
                    layout: SessionLayout::Pane(0),
                    panes: vec![SessionPane {
                        active: Some(0),
                        tabs: vec![SessionTab {
                            path: saved.clone(),
                            preview: false,
                            view: ViewState::default(),
                        }],
                    }],
                    active_pane: 0,
                    sidebar_width: 240.,
                    expanded_dirs: vec!["src".into(), "src/nested".into()],
                    zoom: 100,
                    sync_scroll: false,
                },
            )],
        )
        .unwrap();
        cx.update(|cx| {
            plastext_ui::init(cx);
            init(cx);
            cx.set_global(AppSettings(Arc::default()));
            cx.set_global(plastext_ui::SessionStorage(Some(storage.clone())));
        });
        let welcome = cx.add_window(|w, cx| Workspace::new(None, Arc::default(), w, cx));
        cx.run_until_parked();
        cx.update(|cx| {
            // Simulate two requests racing while the session is being read.
            open_folder(root.clone(), cx);
            open_folder(root.clone(), cx);
        });
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 1);
        welcome
            .read_with(cx, |ws, cx| {
                assert_eq!(ws.root(), Some(root.as_path()));
                assert!(
                    plastext_editor::EditingDocument::all(cx)
                        .iter()
                        .any(|doc| doc.read(cx).path() == saved)
                );
            })
            .unwrap();
        cx.update(|cx| open_files(vec![explicit.clone()], Some(welcome), cx));
        cx.run_until_parked();
        welcome
            .update(cx, |ws, w, cx| {
                ws.should_close_window(w, cx);
            })
            .unwrap();
        cx.run_until_parked();
        let session = Sessions::load(&storage, &root).unwrap().unwrap();
        assert_eq!(
            session.expanded_dirs,
            [PathBuf::from("src"), PathBuf::from("src/nested")]
        );
        assert_eq!(
            session.panes[0]
                .tabs
                .iter()
                .map(|t| &t.path)
                .collect::<Vec<_>>(),
            [&saved, &explicit]
        );
        assert_eq!(session.panes[0].active, Some(1));
    }

    #[gpui::test]
    fn opening_files_keeps_the_project_and_new_window_does_not_reuse_it(cx: &mut TestAppContext) {
        let project = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let paths = [
            project.path().join("first.txt"),
            other.path().join("second.txt"),
        ];
        for path in &paths {
            std::fs::write(path, "content\n").unwrap();
        }
        cx.update(|cx| {
            plastext_ui::init(cx);
            init(cx);
            cx.set_global(AppSettings(Arc::default()));
        });
        let window = cx.add_window(|window, cx| {
            Workspace::new(Some(project.path().to_owned()), Arc::default(), window, cx)
        });
        cx.update(|cx| open_files(paths.to_vec(), Some(window), cx));
        cx.run_until_parked();
        window
            .update(cx, |workspace, _, cx| {
                assert_eq!(workspace.root(), Some(project.path()));
                let documents = plastext_editor::EditingDocument::all(cx);
                for path in &paths {
                    assert!(documents.iter().any(|doc| doc.read(cx).path() == path));
                }
                assert_eq!(cx.windows().len(), 1);
            })
            .unwrap();
        // Dispatch the menu's actual action. Repeated New Window commands must
        // each create a window, even when an empty workspace already exists.
        for expected in [2, 3] {
            cx.update(|cx| cx.dispatch_action(action("File", "New Window").as_ref()));
            cx.run_until_parked();
            assert_eq!(cx.update(|cx| cx.windows().len()), expected);
        }
        // Opening an existing project uses its window without replacing tabs.
        cx.update(|cx| {
            open_window(
                WindowRequest {
                    root: Some(project.path().to_owned()),
                    files: Vec::new(),
                },
                None,
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.windows().len()), 3);
        assert_eq!(
            cx.update(|cx| plastext_editor::EditingDocument::all(cx).len()),
            2
        );
    }
}
