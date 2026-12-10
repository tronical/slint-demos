#!/bin/sh
# SPDX-License-Identifier: MIT

# Usage: build-wasm.sh <demo> <out>
# Builds the web version of the demo in the directory <demo> with wasm-pack,
# and puts its page and the build into the directory <out>.

set -eu

demo=$1
mkdir -p "$2/pkg"
out=$(cd "$2" && pwd)

cd "$demo"
# A demo's Cargo.toml has the lines that its web build adds commented out.
sed -i.orig 's/^#wasm# //' Cargo.toml
trap 'mv Cargo.toml.orig Cargo.toml' EXIT
wasm-pack build --release --target web -- --locked

cp index.html "$out/"
cp pkg/*.js pkg/*.wasm "$out/pkg/"
