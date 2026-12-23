#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use app::{AppInit, RevealApp};
use clap::Parser;
use futures::StreamExt;
use gpui::{
    App, AppContext, Application, Bounds, Entity, WindowBounds, WindowHandle, WindowOptions, px,
    size,
};
use reveal::config::Configuration;
use reveal::input::Bindings;
use reveal::viewer::Viewer;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Parser)]
#[command(name = "Reveal")]
struct Args {
    path: Option<PathBuf>,
}

/// The single main window lives across close/reopen cycles. Keeping its view
/// entity alive preserves the viewer, settings and background ticker when
/// macOS closes the window without quitting the app.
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
        (app.cache.window.clone(), app.config.window.start_fullscreen)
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
            titlebar: Some(app::titlebar::titlebar_options("Reveal")),
            window_decorations: Some(gpui::WindowDecorations::Client),
            app_owns_titlebar_drag: true,
            ..Default::default()
        },
        |window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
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
    reveal::panic_report::install();
    env_logger::init();
    let args = Args::parse();

    std::thread::spawn(reveal::decode::warm_font_database);

    let config = Configuration::load();
    reveal::ui::sync_palette_file();
    let mut bindings = Bindings::default();
    if let Some(overrides) = config.bindings.as_ref() {
        bindings.apply_overrides(overrides);
    }

    let mut viewer = Viewer::new();
    viewer.set_viewport(1280.0, 800.0);
    viewer.set_antialias(config.window.antialias);
    if let Some(path) = args.path.as_deref() {
        viewer.open(path);
    }

    let cache = reveal::config::Cache::load();
    let init = AppInit { config, bindings, viewer, cache };

    let main_window = Rc::new(RefCell::new(MainWindow::default()));
    let (open_tx, mut open_rx) = futures::channel::mpsc::unbounded::<()>();

    let application = Application::with_platform(gpui_platform::current_platform(false));
    application.on_open_urls(move |urls| {
        reveal::drop::request_open(reveal::drop::paths_from_urls(urls));
        let _ = open_tx.unbounded_send(());
    });
    {
        let main_window = main_window.clone();
        application.on_reopen(move |cx| {
            show_main_window(&main_window, cx);
        });
    }

    application.run(move |cx: &mut App| {
        let view = cx.new(|cx| RevealApp::new(init, cx));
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
            if state
                .handle
                .is_some_and(|handle| gpui::AnyWindowHandle::from(handle).window_id() == window_id)
            {
                state.handle = None;
            }
        })
        .detach();

        show_main_window(&main_window, cx);

        cx.spawn(async move |cx| {
            while open_rx.next().await.is_some() {
                cx.update(|cx: &mut App| {
                    let requested = reveal::drop::take_requested();
                    let view = main_window.borrow().view.clone();
                    if let Some(view) = view
                        && !requested.is_empty()
                    {
                        view.update(cx, |app, cx| {
                            app.open_dropped(&requested);
                            cx.notify();
                        });
                    }
                    show_main_window(&main_window, cx);
                });
            }
        })
        .detach();
    });
}
