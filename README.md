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

## Intelligence CLI

Build the macOS client with `cargo build --release --locked -p lgi`. Inspect the contract with `target/release/lgi capabilities --json`. Without a configured server or session, `pbpaste | target/release/lgi works collect --stdin --domain ADHD --l1 --dry-run --json` parses a single share offline.

For online use, set `LGI_SERVER` to the intended Intelligence origin and run `lgi auth login`. The default origin is the team website. The API and database must include migration `0289_note_jobs`. Use `lgi doctor --domain NAME --json` to check the selected server, login, note job schema, station, media queue, executor and L1 configuration without creating a job or contacting a model. Choose `--for targets|collect|l1|research` to check a specific operation (default: capture plus research). A blocked check exits 4, an inconclusive check 6. Without a domain the report covers the environment only. Run a work-specific preview to verify materials. Adding a target leaves patrol settings unchanged. Collection and L1 require explicit `--apply`. Keep the returned job reference and use `lgi jobs wait JOB --json` to continue waiting.

Run `cargo test --locked -p lgi` and `LGI_CLI_PROOF=1 bash scripts/test-collection-single-run-postgres.sh` for the CLI contract and disposable PostgreSQL/loopback proof.
