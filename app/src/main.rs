//! The J4n desktop app: one window over a running J4n's data socket (STAGE4B), or over a fixture file.
//!
//! ```text
//! j4n-app [--fixture FILE] [--screen NAME] [--size WxH] [--palette NAME] [--mode dark|light] [--private off|on|bars] [--no-motion] [--project NAME]
//! ```

use gpui::{App, AppContext, Application, Bounds, WindowBounds, WindowOptions, px, size};
use j4n_app::model::shell::ConnState;
use j4n_app::model::panels::Panel;
use j4n_app::model::{Store, Surface};
use j4n_app::model::chat::Feed;
use j4n_app::private::Private;
use j4n_app::theme::{Mode, Palette, Theme};
use j4n_app::model::Note;
use j4n_app::remember::{self, Look};
use j4n_app::{fonts, icons, screens, shell, source};
use std::path::PathBuf;

const USAGE: &str = "usage: j4n-app [--fixture FILE] [--screen NAME] [--size WxH] [--palette NAME] [--mode dark|light] [--private off|on|bars] [--steps live|folded] [--no-motion] [--project NAME]
  --fixture FILE  show a fixture (app/fixtures/*.json) instead of a running J4n
  --screen NAME   open on: shell chat split approval[-open|-closed][:X[n]] tasks[-open] log palette settings usage connect packs first-run terminal browser
                  (tasks, log, terminal and browser show their panel over the chat), then panels to show, after commas:
                  `chat,waiting,terminal` (one that cannot dock opens as the drawer)
  --size WxH      the window's size in logical pixels (default 1280x800)
  --palette NAME  tidewater verdigris lichen damson sumi (default tidewater)
  --mode          dark or light (default: dark, or the mode chosen in the app)
  --private WORD  off, on (no account's usage) or bars (the windows' % only), while the screen is shared (default: off,
                  or the word chosen in the app)
  --steps WORD    live (each step of a turn in its place as it comes) or folded (under one chip) (default: live, or the
                  word chosen in the app)
  --no-motion     nothing moves
  --project NAME  the served project to attach to (default: the first in the run folder)
  --list          the served projects in the run folder, and quit";

#[derive(Default)]
struct Args {
    fixture: Option<PathBuf>,
    screen: Option<String>,
    size: (f32, f32),
    palette: Option<Palette>,
    mode: Option<Mode>,
    private: Option<Private>,
    steps: Option<Feed>,
    motion: Option<bool>,
    project: Option<String>,
    list: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args { size: (1280.0, 800.0), ..Args::default() };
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
                a.palette = Some(Palette::by_name(&v).ok_or_else(|| format!("--palette {v}: one of tidewater verdigris lichen damson sumi"))?);
            }
            "--mode" => {
                let v = value()?;
                a.mode = Some(Mode::by_name(&v).ok_or_else(|| format!("--mode {v}: dark or light"))?);
            }
            "--private" => {
                let v = value()?;
                a.private = Some(Private::by_name(&v).ok_or_else(|| format!("--private {v}: off, on or bars"))?);
            }
            "--steps" => {
                let v = value()?;
                a.steps = Some(Feed::by_name(&v).ok_or_else(|| format!("--steps {v}: live or folded"))?);
            }
            "--no-motion" => a.motion = Some(false),
            "--project" => a.project = Some(value()?),
            "--list" => a.list = true,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("{other}: no such option\n{USAGE}")),
        }
    }
    Ok(a)
}

/// `--screen`: what the window opens on, then the panels shown (`chat,waiting,terminal`).
fn open_on(store: &mut Store, screen: &str) -> Result<(), String> {
    let mut parts = screen.split(',');
    let screen = parts.next().unwrap_or_default();
    for name in parts {
        let panel = Panel::by_name(name).ok_or_else(|| format!("--screen {name}: no such panel (waiting tasks log terminal browser)"))?;
        store.show_panel(panel);
    }
    if screen.starts_with("approval") {
        return screens::approval::open_on(store, screen);
    }
    // the Tasks panel with Done and J4n's own helper tasks listed, for a shot of every row
    if screen == "tasks-open" {
        (store.tasks.view.done, store.tasks.view.helpers) = (true, true);
        store.ui.surface = Surface::Chat;
        store.show_panel(Panel::Tasks);
        return Ok(());
    }
    let ui = &mut store.ui;
    match screen {
        "shell" | "chat" => ui.surface = Surface::Chat,
        "split" => {
            ui.surface = Surface::Chat;
            ui.split = true;
        }
        "tasks" => store.show_panel(Panel::Tasks),
        "log" => store.show_panel(Panel::Log),
        "palette" => ui.palette_open = true,
        "settings" => ui.surface = Surface::Settings,
        "usage" => ui.surface = Surface::Usage,
        "connect" => ui.surface = Surface::Connect,
        "packs" => ui.surface = Surface::Packs,
        "first-run" => ui.surface = Surface::FirstRun,
        "terminal" => store.show_panel(Panel::Terminal),
        "browser" => store.show_panel(Panel::Browser),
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
    // The layout remembered from the last run (never on a fixture). A file that cannot be read is set aside and said so.
    let keep = remember::file_for(args.fixture.is_some());
    let mut file_look = None;
    if let Some(path) = &keep {
        match remember::read(path) {
            remember::Read::Found(r) => {
                store.ui.panels = r.panels();
                store.ui.split = r.split;
                (store.tasks.view.done, store.tasks.view.helpers) = (r.tasks.done, r.tasks.helpers);
                file_look = Some(r.look);
            }
            remember::Read::None => {}
            remember::Read::Bad(why) => store.shell.note = Some(Note { text: why, bad: true }),
        }
    }
    // The size the window opens at, so panels shown before the first frame dock or open as the drawer as they will draw.
    store.run.win = args.size;
    if let Some(screen) = &args.screen
        && let Err(why) = open_on(&mut store, screen)
    {
        eprintln!("{why}");
        std::process::exit(2);
    }

    Application::new().with_assets(icons::Assets).run(move |cx: &mut App| {
        fonts::add(cx);
        shell::keys::bind(cx);
        let bounds = Bounds::centered(None, size(px(args.size.0), px(args.size.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("j4n-app".into()),
            window_min_size: Some(size(px(480.0), px(360.0))),
            ..WindowOptions::default()
        };
        let fixture = args.fixture.is_some();
        let project = args.project.clone();
        // The flags win for this run; else the remembered look; else the defaults (dark: the desktop's mode only when chosen).
        let follow = args.mode.is_none() && file_look.as_ref().is_some_and(remember::Look::follows);
        let palette = args.palette.or_else(|| file_look.as_ref().and_then(|l| l.palette())).unwrap_or_default();
        let mode = remember::start_mode(args.mode, file_look.as_ref());
        let motion = args.motion.or_else(|| file_look.as_ref().map(|l| l.motion)).unwrap_or(true);
        let private = args.private.or_else(|| file_look.as_ref().and_then(|l| l.private())).unwrap_or_default();
        let steps = args.steps.or_else(|| file_look.as_ref().and_then(|l| l.steps())).unwrap_or_default();
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title("J4n");
            let mode = mode.unwrap_or_else(|| Mode::of(window.appearance()));
            let mut theme = Theme::new(palette, mode, motion);
            theme.follow = follow;
            theme.private = private;
            j4n_app::private::set_shown(private);
            theme.steps = steps;
            cx.set_global(theme);
            cx.set_global(source::Outbox::default());
            let store = cx.new(|_| store);
            if !fixture {
                source::live::start(store.clone(), project, cx);
            }
            let reg = screens::register_all(&store, window, cx);
            let keep = keep.map(|path| shell::Keep::new(path, file_look, Look::of(cx.global::<Theme>())));
            cx.new(|cx| shell::Shell::new(store, reg, keep, window, cx))
        });
        match opened {
            Ok(main) => {
                // Only the main window's close quits; the panels that were out come back in their own windows.
                if let Ok(store) = main.update(cx, |shell, _, _| shell.store()) {
                    shell::window::watch(main.window_id(), store.clone(), cx);
                    shell::window::reopen(main.into(), &store, cx);
                }
            }
            Err(e) => {
                eprintln!("j4n-app: no window: {e}");
                cx.quit();
            }
        }
    });
}
