#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$project_root"

base_ref="${1:-origin/main}"
base_commit="$(git rev-parse --verify --end-of-options "${base_ref}^{commit}")"
comparison="$(git merge-base "$base_commit" HEAD)"

# No database, providers, package installs, or builds. Fail before expensive CI.
git diff --check "$comparison" --
bash scripts/check-project-governance.sh "$comparison"
node scripts/check-crate-architecture.mjs
node scripts/check-migration-manifest.mjs "$comparison"
node scripts/check-repo-invariants.mjs
node scripts/check-web-react-boundary.mjs
python3 -B apps/web/cli-guide/sync.py --check
# LIDS runtime tokens, component contracts, bindings, and font manifest checks.
node scripts/lids.mjs check
node --test scripts/check-document-governance.test.mjs scripts/ci-select.test.mjs scripts/check-state-machines.test.mjs scripts/check-crate-architecture.test.mjs scripts/check-migration-manifest.test.mjs scripts/check-repo-invariants.test.mjs scripts/check-web-react-boundary.test.mjs scripts/check-workspace-clippy.test.mjs scripts/lids.test.mjs
python3 -B scripts/runtime/tests/test_historical_image_backfill.py
# The first state-machine batch is documented in docs/architecture/state-machines.md.
# Doc, migration CHECKs and code literals must agree; reads files only.
node scripts/check-state-machines.mjs

# Include staged, unstaged and untracked files for local use. CI uses the same
# entry point against the PR base. NUL delimiters preserve spaces/newlines.
while IFS= read -r -d '' path; do
  [[ -f "$path" ]] || continue
  case "$path" in
    *.sh) bash -n "$path" ;;
    *.mjs|*.cjs) node --check "$path" ;;
  esac
done < <(git diff --name-only --no-renames -z "$comparison" --; git ls-files --others --exclude-standard -z)

echo "Preflight passed; required module proofs and independent review remain separate."
