#!/usr/bin/env bash
set -euo pipefail

# Keep the original entry point on the same isolated V2 suite as CI.
exec bash "$(dirname "${BASH_SOURCE[0]}")/test-comment-study-productization-postgres.sh"
