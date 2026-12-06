# ADR-0002: f64 world coordinates with camera-relative rendering

Status: accepted

## Context
Survey and GIS drawings use large coordinates. GPUs work in f32 and would jitter.

## Decision
Store geometry in WCS as f64. Rendering subtracts a camera origin on the CPU in f64 and uploads f32 offsets relative to that origin.

## Consequences
The camera origin moves as the view moves, and the renderer must rebase its buffers when it does.
