# Linggan Intelligence — Domain & Judgment Rules

Executable architecture, crate layering, repo hygiene, React boundary, state-machine, and LIDS token/policy checks are enforced by `bash scripts/ci-preflight.sh origin/main` and `apps/web` tests. Only irreducible domain and UI judgment calls remain below.

## Domain Truthfulness
- **Unknown preservation:** `unknown` / unmeasured / empty inputs must stay `unknown` or `None` — never coerce to `0`, `false`, `[]`, `not_found`, `completed`, or `100%`.
- **Quota vs known set:** Only a frozen known target set may compute remaining/unattempted counts or completion percentage. Quota-bounded captures (`max_quota`) must never fabricate `remaining = quota - acquired` or completion percentage.
- **No semantic compression:** Keep per-layer outcomes and batch status separate. Partial failure of one layer must not invalidate already-acquired valid sibling layers or collapse everything into a single lossy `ok: bool`.
- **Evidence immutability & strict wire validation:** Evidence is append-only (never silently overwrite). Reject unknown wire fields (`#[serde(deny_unknown_fields)]`), blank/duplicate identifiers, and inconsistent counts with typed errors; no silent fallback or defaults.
- **Proof boundaries:** Compile, mocks, or HTTP 200 do not prove live end-to-end behavior. Real external capture, model calls, production writes, or irreversible actions require explicit user authorization.

## UI Honesty & LIDS Judgment
- **Chinese-first interface:** All user-facing labels, states, and actions must be self-explanatory in Chinese. English is allowed only for (1) machine facts (IDs, timestamps, versions), (2) closed-set system status enums (`UNKNOWN`, `PARTIAL`, etc.), and (3) structural numbers — never descriptive English labels.
- **Four data boundaries:**
  1. Long text: titles use 2-line clamp (`line-clamp: 2`) without fixed `min-height`; author names use single-line ellipsis.
  2. Missing fields: never render blank or fake defaults — missing author explicitly displays `作者未知`.
  3. Zero vs unknown vs large counts: reuse `formatCountBoundary` / `humanMoment` from `apps/web/src/shared/formatting.ts` (`0` → `0`, `null` → `—`, `>=10,000` → `万` with exact integer on hover/`title`, `tabular-nums`).
  4. Unknown status: render neutral/gray with `UNKNOWN` (and Chinese meaning) plus next-action hint — never red/danger error styling.
- **Tokens:** Consume `--lgi-*` CSS variables from `apps/web/src/styles/lids_tokens.css` only; never hardcode colors or pixel sizes in `.module.css`.

## Commands
- Preflight: `bash scripts/ci-preflight.sh origin/main`
- Rust tests: `cargo test -p <crate> --offline --locked`
- Web checks: `npm --prefix apps/web run typecheck && npm --prefix apps/web run lint`
- Web tests: `cd apps/web && npx vitest run --environment=node src/test/ src/shared/formatting.test.ts`
