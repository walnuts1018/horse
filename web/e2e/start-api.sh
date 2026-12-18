#!/usr/bin/env bash
set -euo pipefail
if [[ -n ${HORSE_E2E_BIN_DIR:-} ]]; then
    "$HORSE_E2E_BIN_DIR/horse-e2e-fixture"
    exec "$HORSE_E2E_BIN_DIR/horse-api"
fi

mise exec -- cargo run --quiet -p horse-e2e-fixture
exec mise exec -- cargo run --quiet -p horse-api
