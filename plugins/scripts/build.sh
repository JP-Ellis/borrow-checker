#!/usr/bin/env bash
# Build all WASM plugins and stage them under target/plugins/, and the report
# plugin the tests run under target/plugin-fixtures/, which no shipped build
# reads.
#
# For each plugin:
#   1. Compile to wasm32-wasip2 via cargo.
#   2. Optionally optimise with wasm-opt -O2.
#
# Requires: cargo, optionally wasm-opt.
set -euo pipefail

WORKSPACE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PLUGINS_OUT="$WORKSPACE_ROOT/target/plugins"
FIXTURES_OUT="$WORKSPACE_ROOT/target/plugin-fixtures"

if command -v wasm-opt &>/dev/null && wasm-opt --version &>/dev/null 2>&1; then
  WASM_OPT=true
  echo "info: wasm-opt found — optimising wasm binaries with -O2"
else
  WASM_OPT=false
  echo "info: wasm-opt not found — copying wasm binaries without optimisation"
fi

# Builds the crate `bc-plugin-$1` and stages it as the file $2.
build() {
  local name="$1" wasm_dest="$2"
  echo "==> Building plugin: $name"

  cargo rustc --release --target wasm32-wasip2 \
    --manifest-path "$WORKSPACE_ROOT/Cargo.toml" -p "bc-plugin-$name" \
    --crate-type cdylib

  # Cargo uses underscores in artifact names: bc-plugin-csv → bc_plugin_csv.wasm
  local wasm_src="$WORKSPACE_ROOT/target/wasm32-wasip2/release/bc_plugin_${name//-/_}.wasm"

  if [[ ! -f "$wasm_src" ]]; then
    echo "error: expected wasm artifact not found: $wasm_src" >&2
    exit 1
  fi

  mkdir -p "$(dirname "$wasm_dest")"
  if $WASM_OPT; then
    wasm-opt -O2 -o "$wasm_dest" "$wasm_src"
  else
    cp "$wasm_src" "$wasm_dest"
  fi
  echo "    wasm  → $wasm_dest"
}

for manifest in "$WORKSPACE_ROOT"/plugins/*/Cargo.toml; do
  name="$(basename "$(dirname "$manifest")")"
  build "$name" "$PLUGINS_OUT/$name.wasm"
done
build fixture-report "$FIXTURES_OUT/fixture.wasm"

echo "Done. Plugins staged in $PLUGINS_OUT, fixtures in $FIXTURES_OUT"
