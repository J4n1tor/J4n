# Third-party material in the J4n desktop app

The app (`app/`) is licensed under MIT or Apache-2.0, as J4n is. Its binary embeds the fonts below, each under its own
license; the full text of each license is next to the font in `assets/fonts/`. The Rust crates the app is built from are
listed by `app/Cargo.lock`; their licenses are in each crate's source.

| font | files | version | license | source |
|---|---|---|---|---|
| Hanken Grotesk | `HankenGrotesk-Regular.ttf` (400), `HankenGrotesk-SemiBold.ttf` (600), `HankenGrotesk-ExtraBold.ttf` (800) | 3.014 | SIL Open Font License 1.1 (`HankenGrotesk-OFL.txt`) | https://github.com/marcologous/hanken-grotesk, `fonts/ttf/` at commit eff37d18946b018ad239cf5fd3992db5d19b82a0 |
| Fragment Mono | `FragmentMono-Regular.ttf` (400) | 1.011 | SIL Open Font License 1.1 (`FragmentMono-OFL.txt`) | https://github.com/google/fonts, `ofl/fragmentmono/` at commit 8f6cd0c1cdf938a8a31e246d8a9ba09b5f6cc830 |
| Rubik Mono One | `RubikMonoOne-Regular.ttf` (400), the wordmark only | 2.000 | SIL Open Font License 1.1 (`RubikMonoOne-OFL.txt`) | https://fonts.google.com/specimen/Rubik+Mono+One (google/fonts `ofl/rubikmonoone/`); the file the brand renderer `scripts/brand/render.py` sets the wordmark with, sha256 `b22624b6a36e543e942106edfccd198c50b57b65b924bfe02a6f0a5699429e6b` |

The key ring beside the wordmark is J4n's own mark (`assets/png/mark-16.png`, `mark-32.png` at the repository's root).

Hanken Grotesk is taken from its upstream repository, not from google/fonts: google/fonts ships it only as one variable
font (`HankenGrotesk[wght].ttf`), and gpui 0.2.2's Linux text system does not apply font variations, so 600 and 800 would
draw as 400. The upstream static files are the same family under the same license; the license text is the one google/fonts
ships for the family.
