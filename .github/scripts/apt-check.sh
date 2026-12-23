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
apt-cache policy reborn | tee /dev/stderr | grep -q " stable/main " || { echo "not installed from the repository"; exit 1; }

echo "--- update from an older version"
apt-get install -y -qq --no-install-recommends sudo >/dev/null
useradd --create-home tester
echo "tester ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/tester
current=$(dpkg-query -W -f '${Version}' reborn)
work=$(mktemp -d)
chmod 755 "$work"
(cd "$work" && apt-get download -qq reborn && dpkg-deb -R reborn_*.deb old)
sed -i "s/^Version: .*/Version: 0.0.1-1/" "$work/old/DEBIAN/control"
dpkg-deb -b "$work/old" "$work/old.deb" >/dev/null
dpkg -i --force-downgrade "$work/old.deb"
su tester -c "reborn update" | grep -F "reborn $current is available, you have 0.0.1-1"
echo y | su tester -c "script -qec 'reborn update' /dev/null"
test "$(dpkg-query -W -f '${Version}' reborn)" = "$current" || { echo "not updated"; exit 1; }
su tester -c "reborn update" | grep -F "no newer version"
echo "--- ok"
