# ADR-0007: UI toolkit is egui

Status: accepted (chosen by naahmed09, 2026-12-06)

## Context
The shared UI layer (`mcad-ui`) must run on native macOS, native Windows and the web from one codebase. Candidates were egui, iced and deferring the decision.

## Decision
Use egui for the shared UI layer. Native menus and file dialogs come from the platform shells.

## Alternatives considered
iced (Elm-style, also MIT). Deferring until Phase 3, which would leave the command line untested until then.

## Consequences
Widgets look custom and do not match native controls. Accessibility and IME must be checked on each platform. Changing this later would touch `mcad-ui` and its callers.
