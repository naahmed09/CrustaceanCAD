# ADR-0012: File compatibility validation as a deferred phase

Status: accepted (2026-12-07)

## Context
Several exit criteria in Phases 1 to 10 need real DWG or DXF files, reference CAD applications, or a corpus from several producers. The owner, naahmed09, currently has no the reference application access and will provide `.dwg` and `.dxf` files later. Without them, Phase 2 exit ("opens 99%+ of the corpus", "matches the DXF export") cannot be measured, and the same is true of the DXF round-trip gate in Phase 1.

## Decision
- All corpus-, reference-app- and real-file-dependent exit criteria move to a new phase, **File compatibility validation**, placed after Phase 2 in `docs/PLAN.md`.
- Feature milestones (Phase 2 P2.2 onward and later) are built from the public specification and our own fixtures. Each one is marked **implemented, unvalidated against real files** in code docs, `docs/STATUS.md` and the plan, until that phase runs.
- No format code is accepted as "validated" on synthetic fixtures alone. Synthetic tests only show internal consistency.
- Clean-room rules still apply. Specification text is cited by section, and no copied material is added to the repository.

## Alternatives considered
- Pause Phase 2 until files arrive: rejected. It stalls work that does not need files.
- Keep the corpus gates in their original phases and mark them failing: rejected. It hides the status and makes CI red for reasons outside the code.
- Renumber all phases: rejected. It is a large churn for no gain. A named deferred section is clearer.

## Consequences
Progress reports must say which milestones are unvalidated. The DXF round-trip and the DWG open rate are not known until the validation phase runs. The validation phase has its own entry criteria: files from naahmed09, a stated license for each, and answers to plan open questions 3 and 4.
