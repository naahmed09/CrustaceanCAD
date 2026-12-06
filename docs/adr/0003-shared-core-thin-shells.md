# ADR-0003: Shared core and thin platform shells

Status: accepted

## Context
Menus, shortcuts, file dialogs and font fallback must feel native on each OS, but the CAD logic must exist once.

## Decision
All logic lives in shared crates. Each app shell (`mcad-mac`, `mcad-win`, `mcad-web`) only supplies windowing, menus and platform services through the `mcad-platform` traits.

## Consequences
Shells stay small. The traits need care, because they are hard to change later.
