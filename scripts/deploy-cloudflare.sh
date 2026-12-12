#!/bin/bash
# Build WASM and deploy to Cloudflare Pages.
# Usage: ./scripts/deploy-cloudflare.sh
#
# Requires: wasm-pack, wrangler (npm i -g wrangler)

set -e

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"
DIST_DIR="$PROJECT_DIR/dist"

echo "=== Step 1: Build WASM module ==="
cd "$PROJECT_DIR"
wasm-pack build --target web --no-default-features --features wasm

echo ""
echo "=== Step 2: Prepare dist/ ==="
rm -rf "$DIST_DIR"
mkdir -p "$DIST_DIR/pkg"

# Copy main HTML as index.html
cp "$PROJECT_DIR/assets/editor.html" "$DIST_DIR/index.html"

# Copy WASM package files
cp "$PROJECT_DIR/pkg/hwp_rs_bg.wasm" "$DIST_DIR/pkg/"
cp "$PROJECT_DIR/pkg/hwp_rs.js" "$DIST_DIR/pkg/"
cp "$PROJECT_DIR/pkg/hwp_rs.d.ts" "$DIST_DIR/pkg/" 2>/dev/null || true

echo ""
echo "=== Step 3: Deploy to Cloudflare Pages ==="
wrangler pages deploy "$DIST_DIR" --project-name hwp-editor

echo ""
echo "=== Done ==="
echo "Site: https://hwp.coreon.build"
