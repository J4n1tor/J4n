#!/usr/bin/env python3
"""Write docs/THIRD-PARTY.md: every crate the J4n binaries are built from, with its version, license and source.

Run from the repository root:  cargo metadata --format-version 1 --locked | python3 scripts/release/third-party.py
The licenses of these crates (MIT, Apache-2.0 and the like) ask that their notices go with the binaries: the release
workflow puts this file into each archive, beside LICENSE-MIT and LICENSE-APACHE.
"""
import json
import sys

meta = json.load(sys.stdin)
members = set(meta["workspace_members"])
used = {n["id"] for n in meta["resolve"]["nodes"]}
pkgs = sorted(
    (p for p in meta["packages"] if p["id"] in used and p["id"] not in members),
    key=lambda p: (p["name"].lower(), p["version"]),
)

out = [
    "# Third-party software in J4n",
    "",
    "J4n is licensed under MIT or Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`). Its binaries are built from the crates below, each under its own license; the",
    "full text of each license is in the crate's source at the link given. `rusqlite` builds SQLite into the binary;",
    "SQLite is in the public domain (https://sqlite.org/copyright.html).",
    "",
    f"{len(pkgs)} crates. This file is made by `scripts/release/third-party.py`; do not edit it by hand.",
    "",
    "| crate | version | license | source |",
    "|---|---|---|---|",
]
for p in pkgs:
    lic = (p.get("license") or ("see " + str(p.get("license_file")))).replace("|", "\\|")
    src = p.get("repository") or p.get("homepage") or f"https://crates.io/crates/{p['name']}"
    out.append(f"| {p['name']} | {p['version']} | {lic} | {src} |")
# The desktop app's fonts are files, not crates: a fixed section, kept in step with app/THIRD-PARTY.md by hand.
out += [
    '',
    '## The desktop app',
    '',
    'The desktop app (`app/`, a workspace of its own) embeds three font families, each under the SIL Open Font License 1.1',
    'with its license text beside it in `app/assets/fonts/`: Hanken Grotesk and Fragment Mono for its text, Rubik Mono One',
    'for the wordmark only. Their sources and versions, and the crates the app is built from (`app/Cargo.lock`), are in',
    '`app/THIRD-PARTY.md`.',
    '',
    '| font | files | license |',
    '|---|---|---|',
    '| Hanken Grotesk | `HankenGrotesk-Regular.ttf`, `HankenGrotesk-SemiBold.ttf`, `HankenGrotesk-ExtraBold.ttf` | SIL OFL 1.1 (`HankenGrotesk-OFL.txt`) |',
    '| Fragment Mono | `FragmentMono-Regular.ttf` | SIL OFL 1.1 (`FragmentMono-OFL.txt`) |',
    '| Rubik Mono One | `RubikMonoOne-Regular.ttf` | SIL OFL 1.1 (`RubikMonoOne-OFL.txt`) |',
]
print("\n".join(out))
