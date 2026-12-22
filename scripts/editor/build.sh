#!/bin/sh
# Bundles the code editor for /bots into server/site/editor.js, which is committed. Needs npm.
set -eu
cd "$(dirname "$0")"
npm ci --no-audit --no-fund
npx esbuild editor.js --bundle --minify --format=esm --outfile=out.js
{ echo "/* Built by scripts/editor/build.sh from CodeMirror and Lezer:"; cat node_modules/codemirror/LICENSE; echo "*/"; cat out.js; } > ../../server/site/editor.js
rm out.js
