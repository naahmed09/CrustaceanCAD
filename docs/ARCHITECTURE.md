# Architecture

Crate map follows the brief (section 3). Dependency direction, from core to edges:

```
mcad-geom → mcad-db → { mcad-dxf, mcad-dwg, mcad-text, mcad-hatch, mcad-dim }
          → mcad-index → mcad-render, mcad-cmd, mcad-input, mcad-lisp, mcad-plot
          → mcad-ui → apps/{mcad-mac, mcad-win, mcad-web}
mcad-platform is depended on by the shells and mcad-ui; it has no dependency on the core.
tools/* depend on the formats and mcad-db only.
```

Threading: the core is single-writer for the document. Regen and IO run on worker threads (rayon natively, Web Workers on web). Details in ADR-0006.

Status: only the empty crates exist. See `docs/STATUS.md`.
