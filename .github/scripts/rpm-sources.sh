#!/bin/sh
# Gathers in the folder $1 what the RPM spec builds from, offline: the sources of the
# current commit, as the tag's archive has them, and the crates they use, vendored.
set -eu
out=$1
version=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[0].version')
mkdir -p "$out"
git archive --prefix="reborn-$version/" -o "$out/reborn-$version.tar.gz" HEAD
stage=$(mktemp -d)
cargo vendor --locked --versioned-dirs "$stage/vendor" >/dev/null
tar -C "$stage" --owner=0 --group=0 --sort=name -czf "$out/reborn-$version-vendor.tar.gz" vendor
rm -rf "$stage"
ls -l "$out"
