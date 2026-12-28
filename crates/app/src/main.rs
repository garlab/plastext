//! The plastext application: startup, windows, single-instance server and session restore (spec §7.3).

mod menus;
mod recents;
mod windows;

use std::{
    env,
    ffi::OsString,
    io, iter,
    process::ExitCode,
    sync::Arc,
    time::{Duration, Instant},
};

use clap::Parser as _;
use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    App, Application, Bounds, Focusable, Global, SharedString, TitlebarOptions, WindowBounds,
    WindowHandle, WindowOptions, actions, prelude::*, px, size,
};
use plastext_cli::Cli;
use plastext_platform::instance::{self, OpenRequest};
use plastext_settings::Settings;
use plastext_ui::Workspace;

use crate::windows::{WindowRequest, window_requests};

actions!(plastext, [Quit]);

/// The settings every new window starts from.
struct AppSettings(Arc<Settings>);

impl Global for AppSettings {}

/// Set by `PLASTEXT_PROFILE_STARTUP`: report how long the first window took
/// to draw, then quit. `plastext-bench launch` runs the app this way.
struct StartupProfile {
    start: Instant,
    reported: bool,
}

impl Global for StartupProfile {}

fn main() -> ExitCode {
    // The renderer never initializes GPUI, AppKit, settings or single-instance IPC.
    #[cfg(target_os = "macos")]
    if env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(
            plastext_platform::tikz::WORKER_ARGUMENT,
        ))
    {
        return match plastext_platform::tikz::worker_main() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("TikZ worker: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--image-worker")) {
        return match plastext_platform::images::worker_main() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Image worker: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--pdf-worker")) {
        return match plastext_platform::pdf::worker_main() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("PDF worker: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mermaid-worker")) {
        return match plastext_platform::mermaid::worker_main() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Diagram worker: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let start = Instant::now();
    #[cfg(feature = "math-spike")]
    if let Some(fonts) = env::var_os("PLASTEXT_MATH_PROBE") {
        return math_probe(&fonts.to_string_lossy(), start);
    }
    // Handles `--help` and `--version`, and rejects bad arguments.
    if Cli::parse().notices {
        print!("{}", plastext_cli::BUNDLED_ASSET_NOTICES);
        return ExitCode::SUCCESS;
    }
    let request = match OpenRequest::from_env() {
        Ok(request) => request,
        Err(err) => {
            eprintln!("plastext: cannot read the working directory: {err}");
            return ExitCode::FAILURE;
        }
    };

    // Later launches hand their arguments over instead of starting another app.
    let (sender, mut requests) = mpsc::unbounded();
    let _server = match instance::listen(move |request| {
        sender.unbounded_send(request).ok();
    }) {
        Ok(server) => Some(server),
        Err(err) if err.kind() == io::ErrorKind::AddrInUse && instance::send(&request).is_ok() => {
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("plastext: later launches will start separate apps: {err}");
            None
        }
    };

    let application = Application::new().with_assets(plastext_ui::Assets);
    let settings = application
        .background_executor()
        .spawn(async { Settings::load() });
    #[cfg(target_os = "macos")]
    {
        // Resolve the UI font while AppKit launches so the first layout can
        // use GPUI's font cache.
        let fonts = application.text_system();
        application
            .background_executor()
            .spawn(async move {
                fonts.resolve_font(&gpui::TextStyle::default().font());
            })
            .detach();
    }
    application.run(move |cx: &mut App| {
        if env::var_os("PLASTEXT_PROFILE_STARTUP").is_some() {
            cx.set_global(StartupProfile {
                start,
                reported: false,
            });
        }
        plastext_ui::init(cx);
        cx.on_action(|_: &Quit, cx| {
            if env::var_os("PLASTEXT_PROFILE_READING").is_some() {
                eprintln!("reading: quit action received");
            }
            plastext_ui::request_quit(cx);
        });
        #[cfg(target_os = "macos")]
        {
            let (requests, mut received) = mpsc::unbounded();
            plastext_platform::quit::install(move || {
                requests.unbounded_send(()).ok();
            })
            .expect("install native quit protection before enabling editing");
            cx.spawn(async move |cx| {
                while received.next().await.is_some() {
                    cx.update(plastext_ui::request_quit).ok();
                }
            })
            .detach();
        }
        menus::init(cx);
        #[cfg(target_os = "macos")]
        if let Err(error) =
            plastext_platform::set_application_icon(include_bytes!("../assets/plastext-dock.png"))
        {
            eprintln!("plastext: {error}");
        }
        recents::init(cx);
        let session_path = if env::var_os("PLASTEXT_PROFILE_STARTUP").is_some()
            || env::var_os("PLASTEXT_PROFILE_READING").is_some()
        {
            None
        } else {
            plastext_settings::session::Sessions::path()
        };
        cx.set_global(plastext_ui::SessionStorage(session_path));
        // Keep the existing last-window exit behavior, including profiling.
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                if env::var_os("PLASTEXT_PROFILE_READING").is_some() {
                    eprintln!("reading: last window closed");
                }
                cx.quit();
            }
        })
        .detach();

        cx.spawn(async move |cx| {
            let (settings, notice) = match settings.await {
                Ok(settings) => (settings, None),
                Err(err) => (
                    Settings::default(),
                    Some(SharedString::from(err.to_string())),
                ),
            };
            let opened = cx.update(|cx| {
                let themes = &settings.theme;
                cx.set_global(plastext_editor::Themes::new(&themes.light, &themes.dark));
                cx.set_global(AppSettings(Arc::new(settings)));
                open(request, notice, cx);
            });
            if opened.is_err() {
                return;
            }
            while let Some(request) = requests.next().await {
                if cx.update(|cx| open(request, None, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    });
    ExitCode::SUCCESS
}

/// Lays out one formula with the Typst math route from inside the app binary,
/// so its size and cold cost can be measured (spec §7.2 math spike).
#[cfg(feature = "math-spike")]
fn math_probe(fonts: &str, start: Instant) -> ExitCode {
    use plastext_math::{Fonts, TypstMath};
    let fonts = match fonts {
        "bundled-math" => Fonts::BundledMath,
        "system" => Fonts::System,
        _ => Fonts::Bundled,
    };
    let laid_out =
        TypstMath::new(fonts).and_then(|math| math.layout(r"\int_0^1 x^2\,dx = \frac{1}{3}", true));
    match laid_out {
        Ok(layout) => {
            eprintln!(
                "math: {layout:?} in {:.2} ms from main",
                start.elapsed().as_secs_f64() * 1000.
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("math: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Opens what a launch asked for, reusing windows that show the same folder,
/// and shows `notice` in the windows it opens.
fn open(request: OpenRequest, notice: Option<SharedString>, cx: &mut App) {
    let args = iter::once(OsString::from("plastext")).chain(request.args.iter().cloned());
    let Ok(cli) = Cli::try_parse_from(args) else {
        return;
    };
    if cli.locations.is_empty() && !cx.windows().is_empty() {
        cx.activate(true);
        return;
    }
    let locations = cli
        .locations
        .into_iter()
        .map(|mut location| {
            location.path = request.resolve(&location.path);
            location
        })
        .collect();

    // Telling files from folders touches the disk, so it happens off the main thread.
    let requests = cx
        .background_executor()
        .spawn(async move { window_requests(locations) });
    cx.spawn(async move |cx| {
        let requests = requests.await;
        cx.update(|cx| {
            for request in requests {
                open_window(request, notice.clone(), cx);
            }
            // Leave focus alone unless the benchmark explicitly requests a
            // foreground window (covered macOS windows stop frame callbacks).
            if should_activate() {
                cx.activate(true);
            }
        })
        .ok();
    })
    .detach();
}

fn should_activate() -> bool {
    env::var_os("PLASTEXT_PROFILE_READING").is_none()
        || env::var_os("PLASTEXT_PROFILE_FOREGROUND").is_some()
}

fn open_window(request: WindowRequest, notice: Option<SharedString>, cx: &mut App) {
    open_window_in(request, notice, None, cx);
}

fn open_window_in(
    request: WindowRequest,
    notice: Option<SharedString>,
    preferred: Option<WindowHandle<Workspace>>,
    cx: &mut App,
) {
    let existing = cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Workspace>())
        .any(|w| {
            w.read(cx)
                .is_ok_and(|ws| ws.root() == request.root.as_deref())
        });
    let path = cx
        .try_global::<plastext_ui::SessionStorage>()
        .and_then(|s| s.0.clone());
    if existing || request.root.is_none() || path.is_none() {
        open_window_restored(request, notice, preferred, None, cx);
        return;
    }
    let root = request.root.clone().unwrap();
    let load = cx
        .background_executor()
        .spawn(async move { plastext_settings::session::Sessions::load(&path.unwrap(), &root) });
    cx.spawn(async move |cx| {
        let (session, notice) = match load.await {
            Ok(session) => (session, notice),
            Err(error) => (
                None,
                Some(SharedString::from(format!(
                    "Couldn't restore the folder session: {error}"
                ))),
            ),
        };
        cx.update(|cx| open_window_restored(request, notice, preferred, session, cx))
            .ok();
    })
    .detach();
}

fn open_window_restored(
    request: WindowRequest,
    notice: Option<SharedString>,
    preferred: Option<WindowHandle<Workspace>>,
    session: Option<plastext_settings::session::Session>,
    cx: &mut App,
) {
    let existing = cx
        .windows()
        .into_iter()
        .filter_map(|window| window.downcast::<Workspace>())
        .find(|window| {
            window
                .read(cx)
                .is_ok_and(|workspace| workspace.root() == request.root.as_deref())
        });
    if let Some(window) = existing {
        recents::record(request.root.as_deref(), cx);
        window
            .update(cx, |workspace, window, cx| {
                for file in request.files {
                    workspace.open_file(file.path, file.line.map(u64::from), window, cx);
                }
                if let Some(notice) = notice {
                    workspace.show_notice(notice, cx);
                }
                window.activate_window();
            })
            .ok();
        return;
    }

    // A blank welcome window is a destination, not an extra window to leave
    // behind after opening a project. Never replace files or pending dialogs.
    if request.root.is_some() {
        let welcome = preferred
            .or_else(|| {
                cx.active_window()
                    .and_then(|window| window.downcast::<Workspace>())
            })
            .filter(|window| {
                window
                    .read(cx)
                    .is_ok_and(Workspace::can_open_folder_in_place)
            })
            .or_else(|| {
                cx.windows()
                    .into_iter()
                    .filter_map(|window| window.downcast::<Workspace>())
                    .find(|window| {
                        window
                            .read(cx)
                            .is_ok_and(Workspace::can_open_folder_in_place)
                    })
            });
        if let Some(window) = welcome {
            let settings = cx.global::<AppSettings>().0.clone();
            recents::record(request.root.as_deref(), cx);
            window
                .update(cx, |workspace, window, cx| {
                    window.set_window_title(&Workspace::title(request.root.as_deref()));
                    *workspace = Workspace::new(request.root, settings, window, cx);
                    if let Some(session) = session {
                        workspace.restore_session(session, window, cx);
                    }
                    for file in request.files {
                        workspace.open_file(file.path, file.line.map(u64::from), window, cx);
                    }
                    if let Some(notice) = notice {
                        workspace.show_notice(notice, cx);
                    }
                    workspace.focus_handle(cx).focus(window);
                    window.activate_window();
                    cx.notify();
                })
                .ok();
            return;
        }
    }

    create_window(request, notice, session, cx);
}

fn create_window(
    request: WindowRequest,
    notice: Option<SharedString>,
    session: Option<plastext_settings::session::Session>,
    cx: &mut App,
) {
    let options = WindowOptions {
        focus: should_activate(),
        kind: if env::var_os("PLASTEXT_PROFILE_READING").is_some()
            && env::var_os("PLASTEXT_PROFILE_KEEP_VISIBLE").is_some()
        {
            gpui::WindowKind::PopUp
        } else {
            gpui::WindowKind::Normal
        },
        titlebar: Some(TitlebarOptions {
            title: Some(Workspace::title(request.root.as_deref())),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1200.), px(780.)),
            cx,
        ))),
        ..Default::default()
    };
    let settings = cx.global::<AppSettings>().0.clone();
    let root = request.root.clone();
    let opening = Instant::now();
    let opened = cx.open_window(options, |window, cx| {
        let profile_reading = env::var_os("PLASTEXT_PROFILE_READING").is_some();
        let mut files = request.files;
        let deferred_files = if profile_reading {
            std::mem::take(&mut files)
        } else {
            Vec::new()
        };
        let workspace = cx.new(|cx| {
            let mut workspace = Workspace::new(request.root, settings, window, cx);
            if let Some(session) = session {
                workspace.restore_session(session, window, cx);
            }
            for file in files {
                workspace.open_file(file.path, file.line.map(u64::from), window, cx);
            }
            if let Some(notice) = notice {
                workspace.show_notice(notice, cx);
            }
            workspace
        });
        let closing = workspace.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            closing
                .update(cx, |workspace, cx| {
                    workspace.should_close_window(window, cx)
                })
                .unwrap_or(true)
        });
        workspace.focus_handle(cx).focus(window);
        if profile_reading {
            let workspace = workspace.downgrade();
            // Measure opening into an interactive window, independently of
            // cold shader compilation and the first window's construction.
            window.on_next_frame(move |window, _| {
                window.refresh();
                window.on_next_frame(move |window, cx| {
                    workspace
                        .update(cx, |workspace, cx| {
                            for file in deferred_files {
                                workspace.open_file(
                                    file.path,
                                    file.line.map(u64::from),
                                    window,
                                    cx,
                                );
                            }
                        })
                        .ok();
                });
            });
        }
        workspace
    });
    match opened {
        Ok(window) => {
            recents::record(root.as_deref(), cx);
            profile_first_frame(window, opening.elapsed(), cx);
        }
        Err(err) => eprintln!("plastext: cannot open a window: {err:#}"),
    }
}

/// When profiling startup, reports once `window` has drawn its first frame, then quits.
fn profile_first_frame(window: WindowHandle<Workspace>, opening: Duration, cx: &mut App) {
    let Some(profile) = cx.try_global::<StartupProfile>() else {
        return;
    };
    if profile.reported {
        return;
    }
    let start = profile.start;
    cx.global_mut::<StartupProfile>().reported = true;
    let millis = |duration: Duration| duration.as_secs_f64() * 1000.;
    window
        .update(cx, |_, window, _| {
            // Frame callbacks run before drawing, so the second one runs after
            // the first frame: an upper bound within one display refresh.
            window.on_next_frame(move |window, _| {
                window.refresh();
                window.on_next_frame(move |_, cx| {
                    eprintln!(
                        "startup: window opened in {:.1} ms, first frame drawn by {:.1} ms",
                        millis(opening),
                        millis(start.elapsed())
                    );
                    cx.quit();
                });
            });
        })
        .ok();
}
