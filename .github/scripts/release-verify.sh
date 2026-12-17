#!/bin/sh
# Checks the release files in $1 as a careful user would, against the public key $2:
# the signature of SHA256SUMS, every checksum, the expected files of version $3, and that
# the binary of the x86_64 tarball runs and tells that version.
set -eu
dir=$1
key=$(realpath "$2")
version=$3

cd "$dir"
for file in \
    "reborn_${version}-1_amd64.deb" "reborn_${version}-1_arm64.deb" \
    "reborn-${version}-1.x86_64.rpm" "reborn-${version}-1.aarch64.rpm" \
    "reborn-${version}-x86_64.tar.gz" "reborn-${version}-aarch64.tar.gz" \
    SHA256SUMS SHA256SUMS.asc; do
    [ -f "$file" ] || { echo "missing: $file"; ls -l; exit 1; }
done

keyring=$(mktemp)
gpg --dearmor < "$key" > "$keyring"
gpgv --keyring "$keyring" SHA256SUMS.asc SHA256SUMS
rm -f "$keyring"
sha256sum --check --strict SHA256SUMS
[ "$(wc -l < SHA256SUMS)" -eq 6 ] || { echo "SHA256SUMS must list the six files"; exit 1; }

stage=$(mktemp -d)
tar -C "$stage" -xzf "reborn-${version}-x86_64.tar.gz"
[ "$("$stage/reborn-${version}-x86_64/reborn" --version)" = "reborn $version" ] || {
    echo "the binary does not tell $version"; exit 1; }
rm -rf "$stage"
echo "--- ok"
