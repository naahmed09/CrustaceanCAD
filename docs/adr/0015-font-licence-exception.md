# ADR-0015: Bundle Liberation fonts under an OFL-1.1 exception for font assets

Status: accepted (2026-12-08)

## Context
The egui shell (ADR-0007) draws text, and egui needs a font to do it. Without one, every label is blank. ADR-0005 allows only MIT, Apache-2.0, BSD-2/3, Zlib, Unicode-3.0, ISC and CC0-1.0. The SIL Open Font License 1.1 (OFL-1.1) is not on that list. egui's own default fonts are OFL-1.1 and Ubuntu-font-1.0, which is not allowed either. The user has chosen to allow OFL-1.1 for bundled font assets only, and asked that fonts under OFL-1.1, MIT or Apache be preferred, and Ubuntu-font-1.0 avoided.

## Decision
- OFL-1.1 is allowed for **font files bundled as assets** only. It is not allowed as a dependency licence in `deny.toml`, so `cargo deny` still rejects any crate under OFL-1.1.
- The bundled fonts are Liberation Sans Regular and Liberation Mono Regular, version 2.1.5 from the `fonts-liberation2` package. They are under OFL-1.1. The OFL text is kept beside them in `crates/mcad-ui/assets/fonts/LICENSE-Liberation-OFL.txt`. The package's copyright file also mentions GPL-2 for build scripts. Those scripts are not in the repository, and the fonts themselves are OFL-1.1 only.
- The 1.x Liberation releases are GPL with a font exception. They must not be used.
- egui is built with its default fonts turned off, so Ubuntu-font-1.0 is not bundled.

## Consequences
- Labels render. The font is loaded by `mcad_ui::shell::install_fonts`.
- Other font files need their own record in LICENSES.md, and each new font needs a decision here or in a later ADR.
- Reserved Font Name clauses in OFL-1.1 apply to modified versions. We do not modify these files.

## Alternatives considered
- **egui default fonts.** Rejected: OFL-1.1 and Ubuntu-font-1.0, the second is not one of the preferred licences.
- **Load a system font at run time.** Rejected as the only route: it would make the screenshots and tests depend on the machine.
- **No font.** Rejected: the shell is unreadable.
