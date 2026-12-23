#!/bin/sh
# Downloads Monty for browsers, the same Python that hosted bots run in, to the folder given. It's Pydantic's own
# build from npm, pinned by checksum. Its version must match sandbox/Cargo.toml and scripts/editor/package.json.
#   scripts/get-monty-web.sh build/monty
set -eu
out=$1
[ ! -f "$out/monty.component.core.wasm.gz" ] || exit 0
sum=29e7f448267419b355e4292ad0ab4e26e1bb4d6f606174e2e1911ea58b8226e3a457df1781d76830cce8593c89b8fa0ca7f932c23afac3e11d64a0f3fdfee55f
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSLo "$tmp/monty.tgz" https://registry.npmjs.org/@pydantic/monty/-/monty-1.7.0.tgz
if command -v sha512sum > /dev/null; then check=sha512sum; else check="shasum -a 512"; fi
echo "$sum  $tmp/monty.tgz" | $check -c - > /dev/null
tar xzf "$tmp/monty.tgz" -C "$tmp"
mkdir -p "$out"
cp "$tmp"/package/dist/worker/component/*.wasm "$out"
gzip -9kf "$out/monty.component.core.wasm"
