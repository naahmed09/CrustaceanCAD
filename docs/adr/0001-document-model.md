# ADR-0001: Document model is the source of truth

Status: accepted

## Context
Rendering, UI and file formats all need to see the same drawing, and undo, redo and reactors must behave the same everywhere (brief section 3).

## Decision
The document database (`mcad-db`) is the only source of truth. Every change goes through a transaction. Renderers, caches and UI are views that subscribe to change notifications.

## Alternatives considered
Scene graph owned by the renderer. Rejected because it would make file formats and undo depend on the GPU layer.

## Consequences
All edits take a write-transaction path, which costs some ceremony. Undo and reactors come for free.
