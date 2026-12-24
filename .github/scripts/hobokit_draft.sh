#!/usr/bin/env bash
set -euo pipefail

test "$TAG" = "$REF_NAME"
python3 .github/scripts/version_pruefen.py "$TAG"
python3 tools/hobokit-release/draft.py stage "$TAG" "$(git rev-parse HEAD)" candidate
