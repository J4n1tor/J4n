//! The J4n desktop app: one window over a running J4n's data socket (STAGE4B), or over a fixture file.
//!
//! ```text
//! j4n-app [--fixture FILE] [--screen NAME] [--size WxH] [--palette NAME] [--mode dark|light] [--no-motion] [--project NAME]
//! ```

use gpui::{App, AppContext, Application, Bounds, WindowBounds, WindowOptions, px, size};
use j4n_app::model::shell::ConnState;
use j4n_app::model::{Store, Surface};
use j4n_app::theme::{Mode, Palette, Theme};
use j4n_app::{fonts, screens, shell, source};
use std::path::PathBuf;

const USAGE: &str = "usage: j4n-app [--fixture FILE] [--screen NAME] [--size WxH] [--palette NAME] [--mode dark|light] [--no-motion] [--project NAME]
  --fixture FILE  show a fixture (app/fixtures/*.json) instead of a running J4n
  --screen NAME   open on: shell chat split approval[-open|-closed][:X[n]] tasks log palette settings usage connect packs first-run terminal browser
  --size WxH      the window's size in logical pixels (default 1280x800)
  --palette NAME  tidewater verdigris lichen damson sumi (default tidewater)
  --mode          dark or light (default: the desktop's)
  --no-motion     nothing moves
  --project NAME  the served project to attach to (default: the first in the run folder)
  --list          the served projects in the run folder, and quit";

#[derive(Default)]
struct Args {
    fixture: Option<PathBuf>,
    screen: Option<String>,
    size: (f32, f32),
    palette: Palette,
    mode: Option<Mode>,
    motion: bool,
    project: Option<String>,
    list: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args { size: (1280.0, 800.0), motion: true, ..Args::default() };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--fixture" => a.fixture = Some(PathBuf::from(value()?)),
            "--screen" => a.screen = Some(value()?),
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or_else(|| format!("--size {v}: want WxH"))?;
                a.size = (w.parse().map_err(|_| format!("--size {v}"))?, h.parse().map_err(|_| format!("--size {v}"))?);
            }
            "--palette" => {
                let v = value()?;
                a.palette = Palette::by_name(&v).ok_or_else(|| format!("--palette {v}: one of tidewater verdigris lichen damson sumi"))?;
            }
            "--mode" => {
                let v = value()?;
                a.mode = Some(Mode::by_name(&v).ok_or_else(|| format!("--mode {v}: dark or light"))?);
            }
            "--no-motion" => a.motion = false,
            "--project" => a.project = Some(value()?),
            "--list" => a.list = true,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("{other}: no such option\n{USAGE}")),
        }
    }
    Ok(a)
}

/// `--screen`: what the window opens on.
fn open_on(store: &mut Store, screen: &str) -> Result<(), String> {
    if screen.starts_with("approval") {
        return screens::approval::open_on(store, screen);
    }
    let ui = &mut store.ui;
    match screen {
        "shell" | "chat" => ui.surface = Surface::Chat,
        "split" => {
            ui.surface = Surface::Chat;
            ui.split = true;
        }
        "tasks" => ui.surface = Surface::Tasks,
        "log" => ui.surface = Surface::Log,
        "palette" => ui.palette_open = true,
        "settings" => ui.surface = Surface::Settings,
        "usage" => ui.surface = Surface::Usage,
        "connect" => ui.surface = Surface::Connect,
        "packs" => ui.surface = Surface::Packs,
        "first-run" => ui.surface = Surface::FirstRun,
        "terminal" => {
            ui.side.term_open = true;
            ui.side.browser_open = false;
        }
        "browser" => ui.side.browser_open = true,
        other => return Err(format!("--screen {other}: no such screen\n{USAGE}")),
    }
    Ok(())
}

fn main() {
    let args = match args() {
        Ok(a) => a,
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(2);
        }
    };
    if args.list {
        let found = source::live::servers();
        if found.is_empty() {
            println!("no J4n serves a data socket in {}", source::live::run_dir().display());
        }
        for (place, sock, _) in found {
            println!("{}  pid {}  api {}  {}", place.project, place.pid, place.api, sock.display());
        }
        return;
    }
    let mut store = match &args.fixture {
        Some(path) => match source::fixture::load(path) {
            Ok(s) => s,
            Err(why) => {
                eprintln!("{why}");
                std::process::exit(1);
            }
        },
        None => {
            let mut s = Store::default();
            s.shell.conn.state = ConnState::Connecting;
            s
        }
    };
    if let Some(screen) = &args.screen
        && let Err(why) = open_on(&mut store, screen)
    {
        eprintln!("{why}");
        std::process::exit(2);
    }

    Application::new().run(move |cx: &mut App| {
        fonts::add(cx);
        shell::keys::bind(cx);
        let bounds = Bounds::centered(None, size(px(args.size.0), px(args.size.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("j4n-app".into()),
            window_min_size: Some(size(px(480.0), px(360.0))),
            ..WindowOptions::default()
        };
        let (fixture, project, palette, mode, motion) = (args.fixture.is_some(), args.project.clone(), args.palette, args.mode, args.motion);
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title("J4n");
            let mode = mode.unwrap_or_else(|| Mode::of(window.appearance()));
            cx.set_global(Theme::new(palette, mode, motion));
            cx.set_global(source::Outbox::default());
            let store = cx.new(|_| store);
            if !fixture {
                source::live::start(store.clone(), project, cx);
            }
            let reg = screens::register_all(&store, window, cx);
            cx.new(|cx| shell::Shell::new(store, reg, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("j4n-app: no window: {e}");
            cx.quit();
        }
        cx.on_window_closed(|cx| cx.quit()).detach();
    });
}
