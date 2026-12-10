# Linggan Intelligence

Vertical-domain continuous intelligence research system built with Rust, PostgreSQL 16, React/TypeScript (`apps/web`), and a controlled MV3 browser collector (`plugins/linggan-intelligence-browser`).

## Quick Start

```bash
./scripts/setup-local-env.sh
./scripts/dev-db.sh up
./scripts/verify-development-environment.sh
```

## Verification

- Preflight & invariants: `bash scripts/ci-preflight.sh origin/main`
- Rust tests: `cargo test -p <crate> --offline --locked`
- Web checks: `npm --prefix apps/web run typecheck && npm --prefix apps/web run lint`
