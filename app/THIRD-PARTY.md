# Third-party material in the J4n desktop app

The app (`app/`) is licensed under MIT or Apache-2.0, as J4n is. Its binary embeds the fonts and the icons below, each
under its own license; the full text of each license is next to the files, in `assets/fonts/` and `assets/icons/`. The Rust crates the app is built from are
listed by `app/Cargo.lock`; their licenses are in each crate's source.

| font | files | version | license | source |
|---|---|---|---|---|
| Hanken Grotesk | `HankenGrotesk-Regular.ttf` (400), `HankenGrotesk-SemiBold.ttf` (600), `HankenGrotesk-ExtraBold.ttf` (800) | 3.014 | SIL Open Font License 1.1 (`HankenGrotesk-OFL.txt`) | https://github.com/marcologous/hanken-grotesk, `fonts/ttf/` at commit eff37d18946b018ad239cf5fd3992db5d19b82a0 |
| Fragment Mono | `FragmentMono-Regular.ttf` (400) | 1.011 | SIL Open Font License 1.1 (`FragmentMono-OFL.txt`) | https://github.com/google/fonts, `ofl/fragmentmono/` at commit 8f6cd0c1cdf938a8a31e246d8a9ba09b5f6cc830 |
| Fragment Mono | `FragmentMono-Italic.ttf` (400 italic) | 1.011 | SIL Open Font License 1.1 (`FragmentMono-OFL.txt`) | https://github.com/google/fonts, `ofl/fragmentmono/` at commit 8db5a9256b34ffad61e53aafeecb4a612faa0080 |

| icons | files | version | license | source |
|---|---|---|---|---|
| Lucide | `messages-square.svg`, `list-checks.svg`, `settings.svg`, `plug.svg`, `hand.svg`, `square-terminal.svg`, `globe.svg`, `scroll-text.svg`, byte for byte with their ISC header comment | lucide-static 1.86.0 | ISC, with the MIT text for the icons drawn from Feather (`assets/icons/LICENSE`) | https://unpkg.com/lucide-static@1.86.0/icons/ (https://github.com/lucide-icons/lucide) |

The wordmark is Hanken Grotesk ExtraBold. The app's icon (`assets/icon/j4n-app.svg`, named by `dist/j4n-app.desktop`) is J4n's
own mark: the 4 of Hanken Grotesk ExtraBold, its outline drawn as a path, on a rounded square. The Open Font License allows
its glyphs to be drawn into artwork; the drawing is not a font.

Hanken Grotesk is taken from its upstream repository, not from google/fonts: google/fonts ships it only as one variable
font (`HankenGrotesk[wght].ttf`), and gpui 0.2.2's Linux text system does not apply font variations, so 600 and 800 would
draw as 400. The upstream static files are the same family under the same license; the license text is the one google/fonts
ships for the family.
