# Changelog

## Unreleased

### Added

- ship changelog.Debian.gz in .deb payload (2026-12-20, `09df64b`)
- add .deb packaging for the SigmaOS Debian overlay (2026-12-20, `caf0f54`)

### Fixed

- strip ELF payload and repair changelog test (2026-12-20, `c85316a`)
- reference common-licenses/GPL-3 in copyright (2026-12-20, `c851160`)
- --help prints usage to stdout and exits 0 (2026-12-15, `23b4a2d`)
- depends_on uses component name SigmaOS-dpkg (fleet convention) (2026-12-08, `8fef465`)

### Changed

- map_version: accept '+' and '~' in Debian revisions (2026-12-09, `8234042`)
- Initial commit: SigmaOS-deb-to-pkg component (2026-12-07, `d635455`)
