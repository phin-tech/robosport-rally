#!/bin/sh
# Bundles the two editors for /bots into server/site, where they're committed: CodeMirror for Python, and
# Blockly for blocks. Also writes examples/blocks.py, what the starting blocks turn into, and
# every-block.py, for scripts/test-api.mjs. Needs npm.
set -eu
cd "$(dirname "$0")"
site=../../server/site
npm ci --no-audit --no-fund
bundle() { # source, result, project, its licence
	npx esbuild "$1" --bundle --minify --format=esm --loader:.py=text --outfile=out.js
	{ echo "/* Built by scripts/editor/build.sh from $3:"; cat "$4"; echo "*/"; cat out.js; } > "$2"
}
bundle editor.js $site/editor.js "CodeMirror and Lezer" node_modules/codemirror/LICENSE
bundle blocks.js $site/blocks.js "Blockly" node_modules/blockly/LICENSE
mkdir -p $site/blockly
cp node_modules/blockly/media/*.svg node_modules/blockly/media/hand*.cur $site/blockly/
npx esbuild starter.js --bundle --platform=node --format=cjs --packages=external --loader:.py=text --outfile=out.cjs
node out.cjs > ../../examples/blocks.py
node out.cjs every > every-block.py
rm out.js out.cjs
