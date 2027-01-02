# SigmaOS-deb-to-pkg

Converts .deb binary packages into Arch-compatible PKGBUILD + pacman packages, enabling Debian applications to run on SigmaOS.

**Status:** Stable · stability `stable` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `debian-package-conversion`, `deb-to-arch-compat`
- **Depends on:** `SigmaOS-dpkg`
- **Test evidence:** `Unit tested (AAA pattern); tests/build-deb.sh PASS`
- **Next milestone:** ISO integration

## Overview

> Converts `.deb` binary packages into Arch-compatible PKGBUILD + pacman packages

Bridges Debian and Arch packaging: takes a `.deb`, extracts its payload and
control metadata, and emits a `PKGBUILD` (+ built `.pkg.tar.zst`) that
`makepkg`/`pacman` can install — enabling Debian applications to run on
SigmaOS without a dpkg database.

## Details

- **Kind:** binary + library (`sigmaos_deb_to_pkg`)
- **Language:** Rust
- **Maturity:** Production — unit tests (AAA pattern); `tests/build-deb.sh`
  PASS
- **Depends on:** `SigmaOS-dpkg`
- **License:** GPL-3.0-or-later

## Build & Test

```sh
cargo build --release
cargo test
cargo clippy -- -D warnings
cargo fmt --check
tests/build-deb.sh
```

## Usage

```sh
sigmaos-deb-to-pkg <package.deb> [--output DIR]
sigmaos-deb-to-pkg info <package.deb>    # inspect control metadata
```

## What's next

ISO integration — shipping the converted-package workflow in the installer.

## See Also

- [SigmaOS-dpkg](https://github.com/AaryanSinghChauhan09/SigmaOS-dpkg) —
  dpkg database implementation this builds on
- [SigmaOS-pkgs](https://github.com/AaryanSinghChauhan09/SigmaOS-pkgs)

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-deb-to-pkg)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
