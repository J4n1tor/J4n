# J4n desktop app

A GPUI window over a running J4n's data socket, or over a fixture file. Its own workspace with a pinned `Cargo.lock` (gpui
0.2.2 builds only with the lock it ships): never `cargo update`.

## Build, run, shoot

```sh
scripts/app-check            # the colour guard and the release build (waits for memory, runs under `capped`)
scripts/app-check all        # also the unit tests and clippy with warnings as errors: once before a commit
$HOME/.cache/j4n-app-target/release/j4n-app --fixture app/fixtures/demo.json
$HOME/.cache/j4n-app-target/release/j4n-app             # live: attaches to `j4n serve` (setting wire.on) through $J4N_HOME/run
scripts/app-shot chat app/fixtures/demo.json 1280x800 out.png
# the icon: the desktop file named by the window's app id, and the icon it names
install -Dm644 app/dist/j4n-app.desktop ~/.local/share/applications/j4n-app.desktop
install -Dm644 app/assets/icon/j4n-app.svg ~/.local/share/icons/hicolor/scalable/apps/j4n-app.svg
```

Options: `--fixture FILE`, `--screen NAME` (shell chat split approval[-open|-closed][:X[n]] tasks log palette settings usage connect
packs first-run terminal browser), `--size WxH`, `--palette tidewater|verdigris|lichen|damson|sumi`, `--mode dark|light`,
`--no-motion`, `--project NAME`, `--list`.

## Layout

| folder | holds | owned by |
|---|---|---|
| `src/theme/` | the role tokens, the five palettes in both modes (`palettes.toml`), the motion switch | the foundation |
| `src/parts/` | every shared part: scales, `Kc`, `Grp`, place tag, chip, caps header, model label, time, switch, status dot, `Mk`, motion, the text field | the foundation |
| `src/shell/` | the window: header, rail (or the bottom bar when narrow), tab strip, panels, status line, the layout at each width, the keys | the foundation |
| `src/source/` | live (two `Link`s on their own threads) and fixture sources, the `Outbox` a screen sends through | the foundation |
| `src/model/<group>.rs` | the view-model of a screen group, every §Data field; a field the core does not send yet names its §Data row | that screen group |
| `src/screens/<group>.rs` | the screen group's views, filling the registry's slots in its `register` | that screen group |
| `fixtures/` | `demo.json` (every screen and state); a screen may add its own `<group>-*.json` | anyone |

A view never names a colour: `cx.theme().t.<role>`. `scripts/app-check` fails on a hex or `rgb(` outside `src/theme/`.
Fixture times (`at_ms`, `asked_ms`, `since_ms`, `started_ms`, `ended_ms`, `touched_ms`) under 10^12 are ages: ms before the
fixture loads.
