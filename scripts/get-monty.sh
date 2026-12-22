#!/bin/sh
# Downloads the Monty worker, the sandboxed Python that hosted bots run in, to the path given.
# It's Pydantic's own build from PyPI, pinned by checksum. Its version must match sandbox/Cargo.toml.
#   scripts/get-monty.sh sandbox/bin/monty
set -eu
out=$1
[ ! -x "$out" ] || exit 0
case "$(uname -s)-$(uname -m)" in
	Linux-x86_64)
		url=fa/b7/220a5bdc710f76ada52396bcb04f75d92a53f8f1cf0d15bfae38ed67128f/pydantic_monty_runtime-1.7.0-py3-none-manylinux_2_28_x86_64.whl
		sum=e7636925b62abb56d411ca49c9be243858e2725c70658d8bd8bd87414901024a ;;
	Linux-aarch64)
		url=0c/10/709dd1372bb6a9e38c8e9289aed9b2942e6d2fb52b3a919881cbe810b82b/pydantic_monty_runtime-1.7.0-py3-none-manylinux_2_28_aarch64.whl
		sum=061c3fc7a3a66726571b467c76aca4b0994b075332d6ce3915e6f79739df3580 ;;
	Darwin-arm64)
		url=1b/ef/f5162238aabab7c44b19062bd44de18da8be1a610b6408a260f5fe436bb1/pydantic_monty_runtime-1.7.0-py3-none-macosx_11_0_arm64.whl
		sum=206a7533bdb1743f6ac1d55dd608dbaca509da7d0c865a9ebc0ea3244d2ca112 ;;
	Darwin-x86_64)
		url=95/51/a61f65ad1c775d381ca9301809606de83942d0965322b0e9cd827dc508fd/pydantic_monty_runtime-1.7.0-py3-none-macosx_10_12_x86_64.whl
		sum=ebc0d9ece29d99917a2754b48c7ba3ec746011403ab1dc2bd073527c38f8c1fd ;;
	*) echo "There's no Monty build for this machine." >&2; exit 1 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSLo "$tmp/monty.zip" "https://files.pythonhosted.org/packages/$url"
if command -v sha256sum > /dev/null; then check=sha256sum; else check="shasum -a 256"; fi
echo "$sum  $tmp/monty.zip" | $check -c - > /dev/null
unzip -qj "$tmp/monty.zip" '*/scripts/monty' -d "$tmp"
mkdir -p "$(dirname "$out")"
install -m 755 "$tmp/monty" "$out"
