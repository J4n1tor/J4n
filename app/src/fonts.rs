//! The two families, embedded: Hanken Grotesk 400/600/800 for the UI, Fragment Mono 400 for code, the terminal and
//! key hints. gpui on Linux matches a family by its exact name and never asks fontconfig, so both are added before the first
//! window and named exactly ([`crate::parts::UI_FONT`], [`crate::parts::MONO_FONT`]). Licences: `assets/fonts/*-OFL.txt`.
//!
//! A third face sets only the wordmark, which is part of the logo (the key ring and the Rubik Mono One wordmark carry
//! over); no text of the UI uses it ([`crate::parts::WORDMARK_FONT`]).

use crate::parts::{MONO_FONT, UI_FONT, WORDMARK_FONT};
use gpui::App;
use std::borrow::Cow;

const FILES: [&[u8]; 5] = [
    include_bytes!("../assets/fonts/HankenGrotesk-Regular.ttf"),
    include_bytes!("../assets/fonts/HankenGrotesk-SemiBold.ttf"),
    include_bytes!("../assets/fonts/HankenGrotesk-ExtraBold.ttf"),
    include_bytes!("../assets/fonts/FragmentMono-Regular.ttf"),
    include_bytes!("../assets/fonts/RubikMonoOne-Regular.ttf"),
];

pub fn add(cx: &mut App) {
    if let Err(e) = cx.text_system().add_fonts(FILES.iter().map(|f| Cow::Borrowed(*f)).collect()) {
        eprintln!("j4n-app: the embedded fonts did not load: {e}");
    }
    let names = cx.text_system().all_font_names();
    for family in [UI_FONT, MONO_FONT, WORDMARK_FONT] {
        if !names.iter().any(|n| n == family) {
            eprintln!("j4n-app: the family {family:?} is not known after loading; text falls back to another face");
        }
    }
}
