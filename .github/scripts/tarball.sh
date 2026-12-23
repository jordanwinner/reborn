#!/bin/sh
# Packs the static binary $1 for the architecture $2 (x86_64, aarch64) with the files it
# is installed with, as reborn-<version>-<arch>.tar.gz in the folder $3:
#   reborn, reborn.service, reborn.desktop, extension/, completions/, README.md, adapters.md, LICENSE
set -eu
binary=$1
arch=$2
out=$3
version=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[0].version')
name=reborn-$version-$arch
stage=$(mktemp -d)

mkdir -p "$stage/$name/extension" "$stage/$name/completions"
install -m 755 "$binary" "$stage/$name/reborn"
install -m 644 dist/systemd/reborn.service dist/autostart/reborn.desktop \
    README.md docs/adapters.md LICENSE "$stage/$name/"
install -m 644 dist/completions/* "$stage/$name/completions/"
cp -r extension/reborn@pro1gramer-hic.github.io "$stage/$name/extension/"
mkdir -p "$out"
tar -C "$stage" --owner=0 --group=0 --sort=name -czf "$out/$name.tar.gz" "$name"
rm -rf "$stage"
