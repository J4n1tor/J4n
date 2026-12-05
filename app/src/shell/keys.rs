//! The window's keys (GPUI-DESIGN "Shell"). `ctrl-` everywhere: gpui reads `cmd-` as Super on Linux. A screen binds its own
//! keys in its own `register`, in its own key context.

use gpui::{App, KeyBinding, actions};

actions!(
    j4n,
    [
        /// Ctrl+K: go or ask.
        OpenPalette,
        /// Ctrl+P: the place of the next line.
        PickPlace,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        Tab9,
        /// Alt+1, Alt+3, Alt+4: the rail's groups (Alt+2 is the Tasks panel's).
        GoChats,
        GoSettings,
        GoConnect,
        /// Ctrl+W
        CloseTab,
        /// Ctrl+\: two chats side by side.
        SplitView,
        /// Ctrl+B: the Browser panel.
        ToggleBrowser,
        /// Ctrl+`: the Terminal panel.
        ToggleTerminal,
        /// Ctrl+J or Alt+2: the Tasks panel.
        ToggleTasks,
        /// Ctrl+Shift+L: the Log panel.
        ToggleLog,
        /// Ctrl+Shift+A: Waiting on you.
        ToggleWaiting,
        /// Ctrl+Shift+O: the panel with the keys out to its own window, or (in that window) back.
        PopOut,
        /// Ctrl+Alt+arrows: the focused panel's dock grows or shrinks.
        GrowLeft,
        GrowRight,
        GrowUp,
        GrowDown,
        /// Esc: back to the message box.
        BackToInput,
        /// Ctrl+Alt+P: the next of the five palettes.
        NextPalette,
        /// Ctrl+Alt+L: dark or light.
        ToggleMode,
        /// Ctrl+Alt+M: all motion on or off.
        ToggleMotion,
        Quit,
    ]
);

pub fn bind(cx: &mut App) {
    let ctx = Some("Shell");
    cx.bind_keys([
        KeyBinding::new("ctrl-k", OpenPalette, ctx),
        KeyBinding::new("ctrl-p", PickPlace, ctx),
        KeyBinding::new("ctrl-1", Tab1, ctx),
        KeyBinding::new("ctrl-2", Tab2, ctx),
        KeyBinding::new("ctrl-3", Tab3, ctx),
        KeyBinding::new("ctrl-4", Tab4, ctx),
        KeyBinding::new("ctrl-5", Tab5, ctx),
        KeyBinding::new("ctrl-6", Tab6, ctx),
        KeyBinding::new("ctrl-7", Tab7, ctx),
        KeyBinding::new("ctrl-8", Tab8, ctx),
        KeyBinding::new("ctrl-9", Tab9, ctx),
        KeyBinding::new("alt-1", GoChats, ctx),
        KeyBinding::new("alt-2", ToggleTasks, ctx),
        KeyBinding::new("alt-3", GoSettings, ctx),
        KeyBinding::new("alt-4", GoConnect, ctx),
        KeyBinding::new("ctrl-w", CloseTab, ctx),
        KeyBinding::new("ctrl-\\", SplitView, ctx),
        KeyBinding::new("ctrl-b", ToggleBrowser, ctx),
        KeyBinding::new("ctrl-`", ToggleTerminal, ctx),
        KeyBinding::new("ctrl-j", ToggleTasks, ctx),
        KeyBinding::new("ctrl-shift-l", ToggleLog, ctx),
        KeyBinding::new("ctrl-shift-a", ToggleWaiting, ctx),
        KeyBinding::new("ctrl-shift-o", PopOut, ctx),
        KeyBinding::new("ctrl-shift-o", PopOut, Some("PanelWindow")),
        KeyBinding::new("ctrl-q", Quit, Some("PanelWindow")),
        KeyBinding::new("ctrl-alt-left", GrowLeft, ctx),
        KeyBinding::new("ctrl-alt-right", GrowRight, ctx),
        KeyBinding::new("ctrl-alt-up", GrowUp, ctx),
        KeyBinding::new("ctrl-alt-down", GrowDown, ctx),
        KeyBinding::new("escape", BackToInput, ctx),
        KeyBinding::new("ctrl-alt-p", NextPalette, ctx),
        KeyBinding::new("ctrl-alt-l", ToggleMode, ctx),
        KeyBinding::new("ctrl-alt-m", ToggleMotion, ctx),
        KeyBinding::new("ctrl-q", Quit, ctx),
    ]);
}
