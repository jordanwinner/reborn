#!/bin/sh
# Gathers the packages and tarballs found under $1 into the folder $2, with SHA256SUMS,
# signed with the secret key of $GNUPGHOME as SHA256SUMS.asc.
set -eu
from=$1
out=$2

mkdir -p "$out"
find "$from" -type f \( -name '*.deb' -o -name '*.rpm' -o -name '*.tar.gz' \) \
    -exec cp {} "$out/" \;
cd "$out"
sha256sum -- *.deb *.rpm *.tar.gz > SHA256SUMS
key=$(gpg --batch --list-secret-keys --with-colons | awk -F: '/^fpr/ { print $10; exit }')
gpg --batch --yes --local-user "$key" --armor --detach-sign -o SHA256SUMS.asc SHA256SUMS
cat SHA256SUMS
