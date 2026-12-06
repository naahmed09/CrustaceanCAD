# ADR-0006: Web threading model

Status: proposed

## Context
Opening a 50 MB DWG must not freeze the browser tab. Threads on the web need cross-origin isolation.

## Decision
Heavy IO and regeneration run in Web Workers. The app sends COOP and COEP headers so `SharedArrayBuffer` is available later. The main thread only handles input and rendering.

## Consequences
Hosting must set the two headers. Until the web shell lands (P0.8), this is untested.
