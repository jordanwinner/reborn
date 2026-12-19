# Releasing

A release is made from `main`, by pushing a version tag. Everything else is automated.

## Before the tag

1. In one pull request, give the new version to:
   - `Cargo.toml`, then `cargo check` for `Cargo.lock`;
   - `debian/changelog` and the `%changelog` of `dist/rpm/reborn.spec`, with what changes for users;
   - `pkgver` in both PKGBUILDs of `dist/aur`.

   `tests/dist.rs` fails while one of them is missing.
2. Merge it once the CI is green.

## The tag

```sh
git switch main && git pull
git tag -a v0.1.0 -m "reborn 0.1.0"
git push origin v0.1.0
```

The tag starts three workflows, which can reach the signing key and the COPR token only because they run for a version tag:

- **release:**
  - checks that the tag is the version of `Cargo.toml`;
  - builds the static binaries, the `.deb`, the `.rpm` and the archives, for x86_64 and aarch64;
  - signs `SHA256SUMS`;
  - checks the signature;
  - publishes the GitHub release.
- **apt:** publishes the APT repository on GitHub Pages, then installs reborn from it on Debian and Ubuntu.
- **copr:** builds the source package on COPR for every Fedora of `god-h1c/reborn`, then installs reborn from it.

## After the tag

1. Check the release files against the key:

   ```sh
   gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum --check --ignore-missing SHA256SUMS
   ```

2. Give both PKGBUILDs the checksums of the new files: run `updpkgsums` in each folder of `dist/aur`. Check that the sums of `reborn-bin` are those of `SHA256SUMS`, and merge them.
3. Push both PKGBUILDs to the AUR, each with its `.SRCINFO` (`makepkg --printsrcinfo > .SRCINFO`).
