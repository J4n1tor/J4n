//! The icons: eight Lucide files (ISC, `assets/icons/LICENSE`), embedded. gpui's `svg()` reads a path through the app's
//! asset source, so [`Assets`] is handed to the app before the first window. A path the source does not have draws nothing
//! and raises no error, so the test below loads every icon and fails on a file no icon names.

use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

/// One subject, one icon, wherever it is drawn: the rail, the bottom bar, the status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Chats,
    /// The tasks page on the rail and the Tasks panel in the status line: the same list.
    Tasks,
    Settings,
    Connect,
    Waiting,
    Terminal,
    Browser,
    Log,
}

impl Icon {
    pub const ALL: [Icon; 8] = [Icon::Chats, Icon::Tasks, Icon::Settings, Icon::Connect, Icon::Waiting, Icon::Terminal, Icon::Browser, Icon::Log];

    /// The icon's path in the asset source, and its bytes.
    fn file(self) -> (&'static str, &'static [u8]) {
        match self {
            Icon::Chats => ("icons/messages-square.svg", include_bytes!("../assets/icons/messages-square.svg")),
            Icon::Tasks => ("icons/list-checks.svg", include_bytes!("../assets/icons/list-checks.svg")),
            Icon::Settings => ("icons/settings.svg", include_bytes!("../assets/icons/settings.svg")),
            Icon::Connect => ("icons/plug.svg", include_bytes!("../assets/icons/plug.svg")),
            Icon::Waiting => ("icons/hand.svg", include_bytes!("../assets/icons/hand.svg")),
            Icon::Terminal => ("icons/square-terminal.svg", include_bytes!("../assets/icons/square-terminal.svg")),
            Icon::Browser => ("icons/globe.svg", include_bytes!("../assets/icons/globe.svg")),
            Icon::Log => ("icons/scroll-text.svg", include_bytes!("../assets/icons/scroll-text.svg")),
        }
    }

    pub fn path(self) -> &'static str {
        self.file().0
    }
}

/// The app's asset source: the icons, nothing else (the fonts are added to the text system directly).
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::ALL.iter().map(|i| i.file()).find(|(p, _)| *p == path).map(|(_, bytes)| Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Icon::ALL.iter().map(|i| i.path()).filter(|p| p.starts_with(path)).map(SharedString::from).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon loads as a 24-grid SVG, and every file in `assets/icons/` is one an icon names: a file renamed or a path
    /// mistyped would draw nothing, silently.
    #[test]
    fn every_icon_loads_and_every_file_is_named() {
        for icon in Icon::ALL {
            let bytes = Assets.load(icon.path()).expect("loads").unwrap_or_else(|| panic!("{icon:?}: {} is not in the source", icon.path()));
            let text = std::str::from_utf8(&bytes).expect("text");
            assert!(text.contains("<svg") && text.contains(r#"viewBox="0 0 24 24""#), "{icon:?}: not a 24-grid SVG");
        }
        let mut listed: Vec<String> = Assets.list("icons/").expect("lists").iter().map(|p| p.to_string()).collect();
        listed.sort();
        listed.dedup();
        assert_eq!(listed.len(), Icon::ALL.len(), "two icons share a file");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        for entry in std::fs::read_dir(&dir).expect("the icons folder") {
            let name = entry.expect("an entry").file_name().to_string_lossy().into_owned();
            if name == "LICENSE" {
                continue;
            }
            let path = format!("icons/{name}");
            assert!(Icon::ALL.iter().any(|i| i.path() == path), "{name} is in assets/icons/ but no icon names it");
        }
        assert!(dir.join("LICENSE").is_file(), "the icons' licence ships with them");
    }
}
