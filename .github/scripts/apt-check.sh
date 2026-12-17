#!/bin/sh
# Checks the APT repository in $1 (a folder or a URL) as a user would use it, as root on
# a fresh Debian or Ubuntu: trust its key, add it, install reborn from it.
set -eu
repo=$1
case $repo in
    http*) url=$repo ;;
    *) url=file://$(realpath "$repo") ;;
esac

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl >/dev/null

install -d -m 755 /etc/apt/keyrings
curl -fsSL "$url/reborn.asc" -o /etc/apt/keyrings/reborn.asc
cat > /etc/apt/sources.list.d/reborn.sources <<SOURCES
Types: deb
URIs: $url
Suites: stable
Components: main
Signed-By: /etc/apt/keyrings/reborn.asc
SOURCES

apt-get update -q 2>&1 | tee /tmp/update.log
if grep -qiE "NO_PUBKEY|not signed|insecure|^(W|E): " /tmp/update.log; then
    echo "the repository is not trusted"
    exit 1
fi
apt-get install -y -q reborn >/dev/null
reborn --version
apt-cache policy reborn | tee /dev/stderr | grep -q "o=reborn,a=stable" || { echo "not installed from the repository"; exit 1; }
echo "--- ok"
