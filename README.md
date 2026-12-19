# SigmaOS-deb-to-pkg

SigmaOS .deb → Arch PKGBUILD converter — convert Debian binary packages for install on SigmaOS.

## Usage

```sh
cargo run -- sigmaos-deb-to-pkg --help
```

Part of the SigmaOS component fleet. See the repository wiki for documentation.

## Packaging

`scripts/build-deb.sh` builds the binary with cargo and packs it as
`sigmaos-deb-to-pkg_<ver>_<arch>.deb` via `dpkg-deb` for the SigmaOS Debian overlay
(`SigmaOS-pkgs-deb`, suite `trixie-sigmaos`). The binary
installs as `/usr/bin/sigmaos-deb-to-pkg` — never the upstream archive name — so
it cannot collide with the corresponding Debian package.
`tests/build-deb.sh` verifies the package. Flags: `--debug`,
`--output=DIR`, `--version=VER` (default `0.1.0-1` from `Cargo.toml`).

## See Also
