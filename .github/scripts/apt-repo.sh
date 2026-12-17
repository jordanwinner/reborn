#!/bin/sh
# Builds the APT repository of reborn in $2 from the .deb files in $1, signed with the
# secret key of $GNUPGHOME:
#   dists/stable/{Release,InRelease,Release.gpg}
#   dists/stable/main/binary-<arch>/Packages{,.gz}
#   pool/main/r/reborn/*.deb
#   reborn.asc, the public key users trust
set -eu
debs=$1
out=$2

rm -rf "$out"
mkdir -p "$out/pool/main/r/reborn"
cp "$debs"/*.deb "$out/pool/main/r/reborn/"
cd "$out"

archs=""
for deb in pool/main/r/reborn/*.deb; do
    arch=$(dpkg-deb --field "$deb" Architecture)
    case " $archs " in *" $arch "*) ;; *) archs="$archs $arch" ;; esac
done
for arch in $archs; do
    dir=dists/stable/main/binary-$arch
    mkdir -p "$dir"
    apt-ftparchive --arch "$arch" packages pool > "$dir/Packages"
    gzip -9 -k -n "$dir/Packages"
done

apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=reborn \
    -o APT::FTPArchive::Release::Label=reborn \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Components=main \
    -o "APT::FTPArchive::Release::Architectures=${archs# }" \
    -o "APT::FTPArchive::Release::Description=reborn, brings the Linux session back after a crash" \
    release dists/stable > Release
mv Release dists/stable/Release

key=$(gpg --batch --list-secret-keys --with-colons | awk -F: '/^fpr/ { print $10; exit }')
gpg --batch --yes --local-user "$key" --clearsign -o dists/stable/InRelease dists/stable/Release
gpg --batch --yes --local-user "$key" --armor --detach-sign -o dists/stable/Release.gpg dists/stable/Release
gpg --batch --armor --export "$key" > reborn.asc
