# CrustaceanCAD

Native 2D/3D CAD in Rust. Editions: macOS, Windows, Web (WASM). Working name; see `docs/PLAN.md`.

## Build

```sh
cargo build --workspace          # all native crates and app shells
cargo test --workspace           # unit and smoke tests
cargo fmt --all -- --check       # formatting gate
cargo clippy --workspace --all-targets -- -D warnings
cargo check --target wasm32-unknown-unknown -p mcad-web -p mcad-geom   # web build check
```

The toolchain is pinned in `rust-toolchain.toml`. Dependency licenses are tracked in `docs/LICENSES.md` once P0.2 lands.

## Web edition

```sh
cargo install wasm-pack          # once
wasm-pack build apps/mcad-web --target web --out-dir www/pkg
python3 apps/mcad-web/www/serve.py 8080   # then open http://localhost:8080
```

The server sends the COOP/COEP headers that threads will need later (ADR-0006).

Pushes to `main` deploy the web edition to GitHub Pages through `.github/workflows/pages.yml`. GitHub Pages cannot send COOP/COEP headers, so the hosted build has no threads yet. Nothing needs them until the Web Worker work lands.

## Native smoke test

```sh
cargo run -p mcad-win -- --smoke   # opens a window, draws one frame, exits 0
```

On Linux CI or a headless box, run under `xvfb-run -a` with Mesa Vulkan drivers installed.

## Layout

- `crates/` library crates, one responsibility each (see `docs/ARCHITECTURE.md`).
- `apps/` thin app shells: `mcad-mac`, `mcad-win`, `mcad-web`.
- `tools/` developer tools: `dwg-inspect`, `corpus-runner`.
- `docs/` plan, status, compatibility matrix, ADRs, format notes.
