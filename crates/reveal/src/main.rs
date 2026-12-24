#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod assets;
mod state;
mod views;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use clap::Parser;
use futures::StreamExt;
use gpui::{App, AppContext, Application, Bounds, Entity, WindowBounds, WindowHandle, WindowOptions, px, size};
use reveal_domain::config::{Cache, Configuration, Paths};
use reveal_domain::decode::{DecoderSet, Fonts};
use reveal_domain::geometry::FitMode;
use reveal_domain::locale::Catalog;
use reveal_domain::viewer::Viewer;

use state::{AppInit, RevealApp};

#[derive(Parser)]
#[command(name = "Reveal", version)]
struct Args {
    path: Option<PathBuf>,
    #[arg(long)]
    fit: Option<String>,
}

#[derive(Default)]
struct MainWindow {
    view: Option<Entity<RevealApp>>,
    handle: Option<WindowHandle<RevealApp>>,
}

fn show_main_window(state: &Rc<RefCell<MainWindow>>, cx: &mut App) {
    let (view, handle) = {
        let state = state.borrow();
        (state.view.clone(), state.handle)
    };
    let Some(view) = view else {
        return;
    };
    if let Some(handle) = handle {
        let activated = handle.update(cx, |app, window, cx| {
            window.activate_window();
            let focus = app.focus.clone();
            window.focus(&focus, cx);
        });
        if activated.is_ok() {
            cx.activate(true);
            return;
        }
        state.borrow_mut().handle = None;
    }
    let (saved, start_fullscreen) = {
        let app = view.read(cx);
        (app.cache.window.clone(), app.config.start_fullscreen)
    };
    let bounds = Bounds {
        origin: gpui::point(px(saved.x as f32), px(saved.y as f32)),
        size: size(px(saved.w.max(1) as f32), px(saved.h.max(1) as f32)),
    };
    let window_bounds = if saved.fullscreen || start_fullscreen {
        WindowBounds::Fullscreen(bounds)
    } else if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    let opening = cx.open_window(
        WindowOptions {
            window_bounds: Some(window_bounds),
            titlebar: Some(views::chrome::titlebar_options("Reveal")),
            window_decorations: Some(gpui::WindowDecorations::Client),
            app_owns_titlebar_drag: true,
            ..Default::default()
        },
        |window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
            let appearance_view = view.clone();
            window
                .observe_window_appearance(move |window, cx| {
                    let dark = state::appearance_is_dark(window.appearance());
                    appearance_view.update(cx, |app, cx| {
                        if app.system_dark != dark {
                            app.system_dark = dark;
                            cx.notify();
                        }
                    });
                })
                .detach();
            view
        },
    );
    let state = state.clone();
    cx.spawn(async move |cx| match opening.await {
        Ok(handle) => {
            state.borrow_mut().handle = Some(handle);
            cx.update(|cx| cx.activate(true));
        }
        Err(e) => log::warn!("failed to open main window: {e}"),
    })
    .detach();
}

fn main() {
    env_logger::init();
    let args = Args::parse();
    let paths = Paths::discover();
    let config = Configuration::load_or_migrate(&paths);
    let bindings = config.bindings();
    let cache = Cache::load(&paths);
    let catalog = Catalog::load(sys_locale::get_locale().as_deref());
    let fonts = Fonts::load();
    let decoders = Arc::new(DecoderSet::new(fonts));
    let viewer = Viewer::new(Arc::clone(&decoders));
    let tiling_session = reveal_domain::config::tiling_session();
    let init = AppInit { config, bindings, viewer, cache, paths, decoders, catalog, tiling_session, initial_path: args.path };
    let fit_initial: Option<FitMode> = match args.fit.as_deref() {
        Some("fit") => Some(FitMode::Fit),
        Some("best") => Some(FitMode::FitBest),
        Some("original") => Some(FitMode::Original),
        _ => None,
    };
    let main_window = Rc::new(RefCell::new(MainWindow::default()));
    let (open_tx, mut open_rx) = futures::channel::mpsc::unbounded::<Vec<PathBuf>>();
    let application = Application::with_platform(gpui_platform::current_platform(false));
    application.on_open_urls(move |urls| {
        let _ = open_tx.unbounded_send(actions::paths_from_urls(urls));
    });
    {
        let main_window = main_window.clone();
        application.on_reopen(move |cx| show_main_window(&main_window, cx));
    }
    application.run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        assets::install_app_icon();
        let view = cx.new(|cx| RevealApp::new(init, cx));
        if let Some(fit) = fit_initial {
            view.update(cx, |app, _cx| {
                for pane in 0..app.visible_panes() {
                    app.pane_mut(pane).set_fit(fit);
                }
            });
        }
        main_window.borrow_mut().view = Some(view.clone());
        let quit_view = view.clone();
        cx.on_app_quit(move |cx: &mut App| {
            quit_view.read(cx).save_cache();
            async {}
        })
        .detach();
        let closed_main = main_window.clone();
        cx.on_window_closed(move |_cx, window_id| {
            let mut state = closed_main.borrow_mut();
            if state.handle.is_some_and(|handle| gpui::AnyWindowHandle::from(handle).window_id() == window_id) {
                state.handle = None;
            }
        })
        .detach();
        show_main_window(&main_window, cx);
        let url_view = view.clone();
        let url_window = main_window.clone();
        cx.spawn(async move |cx| {
            while let Some(paths) = open_rx.next().await {
                if paths.is_empty() {
                    continue;
                }
                url_view.update(cx, |app, cx| app.open_external_paths(&paths, cx));
                cx.update(|cx| show_main_window(&url_window, cx));
            }
        })
        .detach();
    });
}
