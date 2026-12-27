#!/usr/bin/env bash
# Run from the nrz-cli checkout with a local patchbay build.
set -euo pipefail
mkdir -p target
binary=$(cargo test --locked --no-run --message-format=json-render-diagnostics \
    --lib -p nrz-source-publisher --features nrz-contract/codegen |
    jq -r 'select(.target.name=="nrz_source_publisher" and .executable!=null)|.executable')
cp "$binary" target/patchbay-publisher
"${PATCHBAY:-patchbay}" run --timeout 50s --work-dir target/patchbay scripts/patchbay/relay.toml
