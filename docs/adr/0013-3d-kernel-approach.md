# ADR-0013: 3D kernel approach (P10.0)

Status: accepted (2026-12-07, decided by the project team under the license policy in ADR-0005; the spike is in `crates/mcad-brep`)

## Context
Phase 10 needs a solid modeller: primitives, sweeps, booleans, fillets and chamfers, and later SAT read and write. Three kinds of option were open:

1. Write our own B-rep kernel in Rust, with no third-party kernel dependency.
2. Build on a permissively licensed Rust kernel. `truck` is one (Apache-2.0). It was considered but not evaluated in code in this spike.
3. Build on OpenCASCADE or a commercial kernel such as ACIS or Parasolid.

The license policy (ADR-0005) allows MIT, Apache-2.0, BSD, Zlib, ISC, Unicode-3.0 and CC0-1.0, and forbids LGPL. OpenCASCADE is LGPL-2.1, so it fails the policy. ACIS and Parasolid are commercial and cannot be bundled. The brief asks for "our own B-rep kernel".

## Decision
Write our own B-rep kernel, in `mcad-brep`, with no kernel dependency. Start with a topology model that can be validated (closed, oriented, Euler characteristic 2 for genus-0 bodies), then add geometry, primitives, booleans and edge blends one milestone at a time.

We do not take `truck` as a dependency now. We may read its design later, but any code we take from it must be written again in our own style and recorded in `docs/LICENSES.md`. Adding it as a dependency would need a new ADR.

## Consequences
- We own every line of the kernel, so SAT mapping (P10.5) and the exit checks are ours to define and test.
- Booleans are the highest-risk part. The spike does not attempt one. It is recorded as the open risk for P10.3.
- The kernel will take longer to reach booleans than a dependency would. In return, no dependency version or license change can break the modeller.
- Revisit if P10.3 shows the boolean work is out of reach. A new ADR would decide whether to adopt a permissive kernel then.
