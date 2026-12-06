# ADR-0010: Platform service traits before any windowing dependency

Status: accepted (2026-12-06)

## Context
P0.7 needs native windows, which use winit and wgpu. Those crates depend on Unicode-3.0 licensed crates, which are not on the license allowlist yet (plan proposed change 1, awaiting approval).

## Decision
Write the `mcad-platform` service traits now, with no dependencies. Their default methods return `Unsupported`. Windowing code follows once the license question is settled.

## Consequences
The traits can be reviewed and tested before the windowing stack is chosen. Their shape may still change when the windowing code shows what is needed.
