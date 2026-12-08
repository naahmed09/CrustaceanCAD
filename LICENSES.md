# Bundled third-party assets

Crate dependencies are checked by `cargo deny` against `deny.toml` (ADR-0005). This file records the
files that are bundled into the repository and are not Rust crates.

| File | Licence | Source | Where it is used |
|---|---|---|---|
| `crates/mcad-ui/assets/fonts/LiberationSans-Regular.ttf` | SIL OFL 1.1 | fonts-liberation2 2.1.5 | Proportional UI text (`mcad_ui::shell::install_fonts`) |
| `crates/mcad-ui/assets/fonts/LiberationMono-Regular.ttf` | SIL OFL 1.1 | fonts-liberation2 2.1.5 | Monospace UI text (command log, command line) |
| `crates/mcad-ui/assets/fonts/LICENSE-Liberation-OFL.txt` | Copy of the package copyright file, which contains the OFL 1.1 text | fonts-liberation2 2.1.5 | Licence for the two fonts above |

The OFL exception is recorded in docs/adr/0015-font-licence-exception.md. It applies to font files only.
