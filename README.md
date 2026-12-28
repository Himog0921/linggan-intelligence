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

Team setup for Apple silicon Macs lives at [the CLI page](https://intelligence.lingganboom.fun/cli). The installer validates the binary, adds it to the user path and installs the research, watch and topic skills for Codex and existing Claude Code installations. Use a fresh terminal after installation. Restart the agent to discover skills.

    curl -fsS https://intelligence.lingganboom.fun/cli/install.sh | /bin/sh
    lgi whoami
    lgi domains list
    lgi use DOMAIN
    lgi watch -k KEYWORD --dry-run
    lgi jobs
    lgi result

Use lgi login for browser consent or lgi login --no-open to open the printed link manually. Only confirm your own matching pairing code. The site exchanges a short-lived one-time approval for a separate session stored in Keychain. Use lgi auth logout to end it. The legacy terminal flow is available through lgi auth login --password. LGI_PROFILE selects an independent keychain entry for testing. The default domain is scoped to the server and member. Explicit --domain wins.

Admins grant and revoke research per active member and domain at /cli. Grants include reading research materials, registering targets and submitting single-note work within existing team budgets. Jobs remain scoped to the submitter. Team, model and patrol administration remain separate. A submitted job can continue after logout. Use lgi collect for one note and lgi l1 show to read saved research. Insights owns new research through its approval flow. Interactive shortcuts prompt before submission. For scripts, pass --json and use --apply only after authorizing the scope and cost. Keep the original request ID when checking an interrupted submission.

Build the macOS client with `cargo build --release --locked -p lgi`. Inspect the contract with `target/release/lgi capabilities --json`. Without a configured server or session, `pbpaste | target/release/lgi works collect --stdin --domain ADHD --dry-run --json` parses a single share offline.

For online use, set `LGI_SERVER` to the intended Intelligence origin and run `lgi auth login`. The default origin is the team website. The API and database must include migration `0290_cli_team`. Use `lgi doctor --domain NAME --json` to check the selected server, login, note job schema, station, media queue, executor and L1 configuration without creating a job or contacting a model. Choose `--for targets|collect|l1|research` to check a specific operation (default: capture plus research). A blocked check exits 4, an inconclusive check 6. Without an explicit or saved domain the report covers the environment only. Run a work-specific preview to verify materials. Adding a target leaves patrol settings unchanged. Noninteractive collection and L1 require explicit `--apply`. Keep the returned job reference and use `lgi jobs wait JOB --json` to continue waiting.

Run `cargo test --locked -p lgi` and `LGI_CLI_PROOF=1 bash scripts/test-collection-single-run-postgres.sh` for the CLI contract and disposable PostgreSQL/loopback proof.
