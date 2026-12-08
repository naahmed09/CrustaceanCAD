# ADR-0011: Product name is CrustaceanCAD

Status: accepted (2026-12-07); name changed from RustCad to CrustaceanCAD on 2026-12-08

## Context
The project was first called "Meridian CAD" in the roadmap brief and the working plan. The product owner, naahmed09, has said the app is called CrustaceanCAD. Names appear in the README, plan, license, ADRs, window titles, the web page title and crate docs.

## Decision
The product is called CrustaceanCAD. Every user-facing and documentation reference now says CrustaceanCAD: README, LICENSE, `docs/PLAN.md`, ADRs, `deny.toml` comments, window titles for the macOS and Windows shells, and the web page title. The internal `mcad-*` crate and binary prefix stays, because renaming it touches every crate and path and gains nothing for users.

## Rename to CrustaceanCAD
The product was first named RustCad. On 2026-12-08 the owner renamed it CrustaceanCAD to avoid the Rust Foundation trademark on "Rust". The GitHub repository is now `CrustaceanCAD`, and the web edition is served at https://naahmed09.github.io/CrustaceanCAD/. The `mcad-*` crate prefix is unchanged.

## Alternatives considered
- Keep "Meridian CAD": rejected, the owner chose CrustaceanCAD.
- Rename the `mcad-*` crates to `crustaceancad-*`: rejected for now. It is a large mechanical change with no user benefit. It can be done later as its own ADR if the owner wants it.

## Consequences
Names are consistent in user-facing text. Crate names still start with `mcad-`, so the developer docs must say that `mcad` is the internal prefix. Reversing the product name later means another sweep of the same files.
