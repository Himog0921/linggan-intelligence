# Linggan Intelligence

Architecture, crate layering, repo hygiene, React boundary, state-machine, LIDS token/line-clamp/CDN/LANG-05, and quota-fabrication rules are enforced by `bash scripts/ci-preflight.sh origin/main` and `apps/web` tests. Only irreducible judgment rules remain below.

## Domain Truthfulness
- **Unknown preservation:** Never coerce `unknown`, unmeasured, or empty inputs into `0`, `false`, `[]`, `not_found`, `completed`, or `100%`.
- **No semantic compression:** Keep per-layer outcomes and batch status separate; partial layer failure must never invalidate valid acquired sibling layers or collapse to a lossy `ok: bool`.
- **Evidence & authorization:** Evidence is append-only (never silently overwrite). Compile, mocks, or HTTP 200 do not prove live end-to-end behavior. Real external capture, model calls, production writes, or irreversible actions require explicit user authorization.

## UI Honesty & LIDS Judgment
- **Chinese-first interface:** All user-facing labels, states, and actions must be self-explanatory in Chinese. English is allowed only for (1) machine facts (IDs, timestamps, versions), (2) closed-set system status enums (`OK`, `PARTIAL`, `UNKNOWN`, `FAILED`) as secondary Mono text, and (3) structural numbers.
- **Data boundaries:** Reuse `formatCountBoundary`, `humanMoment`, and `authorOrUnknown` from `apps/web/src/shared/formatting.ts`; use `tabular-nums` on counts/timestamps, single-line ellipsis on author names, conditional `<span>` (not `<time>`) when timestamps are missing, and neutral/gray styling (never danger/red) with next-action guidance for `unknown` status.
- **Tokens:** Consume `--lgi-*` CSS variables from `apps/web/src/styles/lids_tokens.css` only (including `var(--lgi-action-border-width)` for borders).

## Commands
- Preflight: `bash scripts/ci-preflight.sh origin/main`
- Rust tests: `cargo test -p <crate> --offline --locked`
- Web checks: `npm --prefix apps/web run typecheck && npm --prefix apps/web run lint`
- Web tests: `cd apps/web && npx vitest run --environment=node src/test/ src/shared/formatting.test.ts`
