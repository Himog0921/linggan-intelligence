# Database

PostgreSQL 16 schema managed via append-only migrations under `database/migrations/`.
State-machine CHECK constraints are verified against `docs/architecture/state-machines.md` by `node scripts/check-state-machines.mjs`.
