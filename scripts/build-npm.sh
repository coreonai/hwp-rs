#!/bin/bash
# Build the WASM npm package.
# Usage: ./scripts/build-npm.sh
#
# Requires: wasm-pack (cargo install wasm-pack)

set -e

echo "=== Building hwp-rs WASM package ==="

# Build with wasm-pack
wasm-pack build --target web --no-default-features --features wasm --scope coreonai

# Copy our custom wrapper and types
cp npm/index.ts pkg/ 2>/dev/null || true
cp npm/index.d.ts pkg/ 2>/dev/null || true

echo ""
echo "Package built in pkg/"
echo "To publish: cd pkg && npm publish --access public"
