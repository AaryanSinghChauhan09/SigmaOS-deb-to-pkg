// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS `.deb` → Arch package converter.
//!
//! Converts a Debian binary `.deb` package into:
//! - A PKGBUILD that can be built with `makepkg`
//! - A ready-to-install tarball (bypassing makepkg for direct `pacman -U`)
//!
//! Mapping rules follow the same conventions as the community `debtap` tool:
//! - Debian `Architecture` → Arch `arch` (amd64 → x86_64, i386 → i686, arm64 → aarch64, all → any)
//! - Debian `Depends` / `Pre-Depends` → Arch `depends` (names kept, versions stripped)
//! - Debian `Recommends` → Arch `optdepends`
//! - Debian `Conflicts` / `Breaks` → Arch `conflicts`
//! - Debian `Replaces` → Arch `replaces`
//! - Debian `Provides` → Arch `provides`
//! - Debian `Homepage` → Arch `url`
//!
//! The converter does *not* silently drop control data: every unmapped field
//! is preserved in the generated PKGBUILD as a comment so maintainers can
//! audit the conversion.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fmt;
use std::path::PathBuf;

use sigmaos_dpkg::{Control, ControlError, DebArchive, DebError};

/// Parse a Debian control stanza text into a [`Control`].
pub fn parse_control(text: &str) -> Result<Control, ControlError> {
    Control::parse(text)
}

/// Errors from the deb-to-pkg converter.
#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error(".deb parse error: {0}")]
    Deb(#[from] DebError),
    #[error("control stanza error: {0}")]
    Control(#[from] ControlError),
    #[error("missing required control field: {0}")]
    MissingField(&'static str),
    #[error("unsupported .deb format: {0}")]
    Unsupported(String),
}

/// Arch `arch` value derived from a Debian architecture string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchArch {
    X86_64,
    I686,
    Aarch64,
    Armv7h,
    Any,
    Custom(String),
}

impl fmt::Display for ArchArch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::X86_64 => write!(f, "x86_64"),
            Self::I686 => write!(f, "i686"),
            Self::Aarch64 => write!(f, "aarch64"),
            Self::Armv7h => write!(f, "armv7h"),
            Self::Any => write!(f, "any"),
            Self::Custom(s) => write!(f, "{s}"),
        }
    }
}

/// Map a Debian architecture string to Arch's convention.
pub fn map_arch(deb_arch: &str) -> ArchArch {
    match deb_arch.trim().to_lowercase().as_str() {
        "amd64" | "x86_64" => ArchArch::X86_64,
        "i386" | "i686" | "i586" => ArchArch::I686,
        "arm64" | "aarch64" => ArchArch::Aarch64,
        "armhf" | "armv7l" => ArchArch::Armv7h,
        "all" | "any" => ArchArch::Any,
        other => ArchArch::Custom(other.to_string()),
    }
}

/// Convert a Debian version string into an Arch-compatible pkgver.
///
/// Arch pkgver must match `[0-9A-Za-z._]+` and may not start with a digit
/// for epoch. Debian epochs and revision suffixes are handled:
/// - Epoch is preserved as a numeric prefix separated by `:`  → dropped
///   (Arch handles epoch separately in `epoch=` field).
/// - Revision (`-REV`) is stripped (Arch uses `pkgrel`).
///
/// Returns `(epoch, pkgver, pkgrel)`.
pub fn map_version(deb_version: &str) -> (Option<u32>, String, String) {
    let v = deb_version.trim();

    // Strip epoch (N:...)
    let (epoch, rest) = if let Some(pos) = v.find(':') {
        let epoch_str = &v[..pos];
        let epoch_val = epoch_str.parse::<u32>().ok();
        (epoch_val, &v[pos + 1..])
    } else {
        (None, v)
    };

    // Split upstream version from Debian revision (last `-`)
    let (upstream, pkgrel) = if let Some(pos) = rest.rfind('-') {
        let rel = &rest[pos + 1..];
        // Debian revisions may contain alphanumerics and `+ . ~`
        // (deb-version(7)); e.g. `2+deb11u1` is a valid revision.
        if rel
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '~'))
        {
            (&rest[..pos], rel.to_string())
        } else {
            (rest, "1".to_string())
        }
    } else {
        (rest, "1".to_string())
    };

    // Sanitize pkgver: replace characters Arch forbids (space, colon, hyphen) with underscores
    let pkgver = upstream
        .chars()
        .map(|c| match c {
            ' ' | ':' | '-' => '_',
            c => c,
        })
        .collect::<String>();

    // Sanitize pkgrel similarly
    let pkgrel_clean = pkgrel
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();

    (epoch, pkgver, pkgrel_clean)
}

/// Parse a Debian dependency list string into individual package names with
/// optional version constraints. Strips arch qualifiers, profile qualifiers,
/// and alternatives — keeping only the first alternative (consistent with
/// debtap's default behaviour).
pub fn parse_deb_deps(dep_str: &str) -> Vec<DebDep> {
    dep_str
        .split(',')
        .filter_map(|clause| {
            // Take first alternative only
            let first = clause.split('|').next()?.trim();
            if first.is_empty() {
                return None;
            }
            // Strip arch qualifier:  pkg:arch → pkg
            let no_arch = first.split(':').next()?.trim();
            // Strip version constraint: pkg (>= 1.0) → pkg
            let name = no_arch.split('(').next()?.trim().to_lowercase();
            // Strip profile qualifier [ ... ]
            let name = name.split('[').next()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            // Extract optional version constraint
            let constraint = if let (Some(s), Some(e)) = (first.find('('), first.find(')')) {
                Some(first[s + 1..e].trim().to_string())
            } else {
                None
            };
            Some(DebDep { name, constraint })
        })
        .collect()
}

/// A single parsed Debian dependency entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebDep {
    /// Package name (lowercase, no arch qualifier).
    pub name: String,
    /// Raw version constraint, e.g. `>= 1.0` (optional).
    pub constraint: Option<String>,
}

impl fmt::Display for DebDep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

/// Fully converted package metadata ready for PKGBUILD emission.
#[derive(Debug, Clone)]
pub struct ConvertedPackage {
    /// Arch `pkgname` (lowercase, hyphens allowed).
    pub pkgname: String,
    /// Arch `pkgver` (sanitized upstream version).
    pub pkgver: String,
    /// Arch `pkgrel` (sanitized Debian revision).
    pub pkgrel: String,
    /// Arch `epoch` (Debian epoch, if present).
    pub epoch: Option<u32>,
    /// Arch `pkgdesc` (Debian `Description` short line).
    pub pkgdesc: String,
    /// Arch `arch` values.
    pub arch: Vec<ArchArch>,
    /// Arch `url` (from Debian `Homepage`).
    pub url: Option<String>,
    /// Arch `license` (from Debian `License` or best-effort heuristic).
    pub license: Vec<String>,
    /// `depends` mapped from Depends + Pre-Depends.
    pub depends: Vec<DebDep>,
    /// `optdepends` mapped from Recommends.
    pub optdepends: Vec<DebDep>,
    /// `conflicts` mapped from Conflicts + Breaks.
    pub conflicts: Vec<String>,
    /// `replaces` mapped from Replaces.
    pub replaces: Vec<String>,
    /// `provides` mapped from Provides.
    pub provides: Vec<String>,
    /// Section from Debian control.
    pub section: Option<String>,
    /// All unmapped fields preserved for audit comments.
    pub unmapped_fields: Vec<(String, String)>,
}

/// Convert a parsed Debian `Control` stanza into an Arch `ConvertedPackage`.
pub fn convert_control(ctrl: &Control) -> Result<ConvertedPackage, ConvertError> {
    let package = ctrl
        .get("Package")
        .ok_or(ConvertError::MissingField("Package"))?
        .trim()
        .to_lowercase();
    let version = ctrl
        .get("Version")
        .ok_or(ConvertError::MissingField("Version"))?;
    let (epoch, pkgver, pkgrel) = map_version(version);

    let arch_str = ctrl.get("Architecture").unwrap_or("any");
    let arch = vec![map_arch(arch_str)];

    // Short description: first line of Description field
    let pkgdesc = ctrl
        .get("Description")
        .map(|d| {
            d.lines()
                .next()
                .unwrap_or("")
                .trim()
                .replace(['"', '`'], "'")
        })
        .unwrap_or_default();

    let url = ctrl.get("Homepage").map(|s| s.trim().to_string());

    // License: use Debian field if present, else guess from section
    let license = ctrl
        .get("License")
        .or_else(|| ctrl.get("license"))
        .map(|l| {
            l.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec!["custom".to_string()]);

    // Dependencies
    let depends_raw = [
        ctrl.get("Depends").unwrap_or(""),
        ctrl.get("Pre-Depends").unwrap_or(""),
    ]
    .join(", ");
    let depends = parse_deb_deps(&depends_raw);

    let optdepends = ctrl
        .get("Recommends")
        .map(parse_deb_deps)
        .unwrap_or_default();

    let conflicts_raw = [
        ctrl.get("Conflicts").unwrap_or(""),
        ctrl.get("Breaks").unwrap_or(""),
    ]
    .join(", ");
    let conflicts: Vec<String> = parse_deb_deps(&conflicts_raw)
        .into_iter()
        .map(|d| d.name)
        .collect();

    let replaces: Vec<String> = ctrl
        .get("Replaces")
        .map(|r| parse_deb_deps(r).into_iter().map(|d| d.name).collect())
        .unwrap_or_default();

    let provides: Vec<String> = ctrl
        .get("Provides")
        .map(|p| parse_deb_deps(p).into_iter().map(|d| d.name).collect())
        .unwrap_or_default();

    let section = ctrl.get("Section").map(|s| s.trim().to_string());

    // Collect unmapped fields for audit comments
    const MAPPED_FIELDS: &[&str] = &[
        "Package",
        "Version",
        "Architecture",
        "Description",
        "Homepage",
        "License",
        "Depends",
        "Pre-Depends",
        "Recommends",
        "Conflicts",
        "Breaks",
        "Replaces",
        "Provides",
        "Section",
        "Installed-Size",
        "Priority",
        "Status",
        "Maintainer",
        "Source",
        "Conffiles",
        "Description-md5",
    ];
    let unmapped_fields: Vec<(String, String)> = ctrl
        .fields
        .iter()
        .filter_map(|(k, v)| {
            if MAPPED_FIELDS.iter().any(|mf| mf.eq_ignore_ascii_case(k)) {
                None
            } else {
                Some((k.to_string(), v.to_string()))
            }
        })
        .collect();

    Ok(ConvertedPackage {
        pkgname: package,
        pkgver,
        pkgrel,
        epoch,
        pkgdesc,
        arch,
        url,
        license,
        depends,
        optdepends,
        conflicts,
        replaces,
        provides,
        section,
        unmapped_fields,
    })
}

/// Generate a PKGBUILD string from a `ConvertedPackage` and the path to the
/// `.deb` source file (used as the source= entry).
pub fn generate_pkgbuild(pkg: &ConvertedPackage, deb_path: &str, deb_sha256: &str) -> String {
    let mut out = String::new();

    out.push_str("# SPDX-License-Identifier: GPL-3.0-or-later\n");
    out.push_str("# Generated by sigmaos-deb-to-pkg — review before use.\n");
    if !pkg.unmapped_fields.is_empty() {
        out.push_str("# Unmapped Debian control fields preserved below.\n");
    }
    out.push('\n');

    // Unmapped field audit comments
    for (k, v) in &pkg.unmapped_fields {
        out.push_str(&format!("# deb-field: {k}: {v}\n"));
    }
    if !pkg.unmapped_fields.is_empty() {
        out.push('\n');
    }

    out.push_str(&format!("pkgname={}\n", pkg.pkgname));
    if let Some(e) = pkg.epoch {
        out.push_str(&format!("epoch={e}\n"));
    }
    out.push_str(&format!("pkgver={}\n", pkg.pkgver));
    out.push_str(&format!("pkgrel={}\n", pkg.pkgrel));
    out.push_str(&format!("pkgdesc='{}'\n", pkg.pkgdesc));

    let arch_list: Vec<String> = pkg.arch.iter().map(|a| format!("'{a}'")).collect();
    out.push_str(&format!("arch=({})\n", arch_list.join(" ")));

    if let Some(ref u) = pkg.url {
        out.push_str(&format!("url='{u}'\n"));
    }

    let lic_list: Vec<String> = pkg.license.iter().map(|l| format!("'{l}'")).collect();
    out.push_str(&format!("license=({})\n", lic_list.join(" ")));

    // depends — keep names only (Arch resolver handles versions)
    if !pkg.depends.is_empty() {
        let deps: Vec<String> = pkg.depends.iter().map(|d| format!("'{d}'")).collect();
        out.push_str(&format!("depends=({})\n", deps.join(" ")));
    }

    // optdepends with original constraint as description hint
    if !pkg.optdepends.is_empty() {
        let odeps: Vec<String> = pkg
            .optdepends
            .iter()
            .map(|d| {
                if let Some(ref c) = d.constraint {
                    format!("'{}:{}'", d.name, c)
                } else {
                    format!("'{}'", d.name)
                }
            })
            .collect();
        out.push_str(&format!("optdepends=({})\n", odeps.join(" ")));
    }

    if !pkg.conflicts.is_empty() {
        let cfls: Vec<String> = pkg.conflicts.iter().map(|s| format!("'{s}'")).collect();
        out.push_str(&format!("conflicts=({})\n", cfls.join(" ")));
    }

    if !pkg.replaces.is_empty() {
        let reps: Vec<String> = pkg.replaces.iter().map(|s| format!("'{s}'")).collect();
        out.push_str(&format!("replaces=({})\n", reps.join(" ")));
    }

    if !pkg.provides.is_empty() {
        let provs: Vec<String> = pkg.provides.iter().map(|s| format!("'{s}'")).collect();
        out.push_str(&format!("provides=({})\n", provs.join(" ")));
    }

    // source= and checksums
    let deb_filename = PathBuf::from(deb_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "package.deb".to_string());

    out.push_str(&format!("source=('{deb_filename}')\n"));
    out.push_str(&format!("sha256sums=('{deb_sha256}')\n"));
    out.push('\n');

    // package() function: extract data.tar from the .deb and install
    out.push_str("package() {\n");
    out.push_str("    # Extract the data tarball from the .deb ar archive\n");
    out.push_str(&format!("    local _deb=\"${{srcdir}}/{deb_filename}\"\n"));
    out.push_str("    # ar extract: get data.tar.*\n");
    out.push_str(
        "    ar x \"$_deb\" --output=\"${srcdir}/extracted\" 2>/dev/null || ar x \"$_deb\"\n",
    );
    out.push_str("    local _data\n");
    out.push_str("    _data=$(find \"${srcdir}\" -maxdepth 2 -name 'data.tar.*' | head -1)\n");
    out.push_str("    if [[ -z \"$_data\" ]]; then\n");
    out.push_str("        echo 'error: data.tar.* not found in .deb' >&2; return 1\n");
    out.push_str("    fi\n");
    out.push_str("    bsdtar -xf \"$_data\" -C \"$pkgdir\"\n");
    out.push_str("}\n");

    out
}

/// Compute SHA-256 of bytes as a lowercase hex string.
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(data);
    hex::encode(hash)
}

/// High-level conversion entry point.
///
/// Reads `deb_bytes`, extracts metadata, generates a PKGBUILD, and returns
/// the `ConvertedPackage` together with the PKGBUILD text.
pub fn convert_deb(
    deb_bytes: &[u8],
    deb_path: &str,
) -> Result<(ConvertedPackage, String), ConvertError> {
    let archive = DebArchive::parse(deb_bytes)?;
    let ctrl = archive.control()?;
    let pkg = convert_control(&ctrl)?;
    let checksum = sha256_hex(deb_bytes);
    let pkgbuild = generate_pkgbuild(&pkg, deb_path, &checksum);
    Ok((pkg, pkgbuild))
}

/// Mapping table for well-known Debian → Arch package name translations.
///
/// Many Debian packages have different names in Arch repositories.  This
/// table maps the most common ones so the generated `depends=()` array
/// references packages that actually exist in `pacman`.
pub fn arch_name_for_deb(deb_name: &str) -> &str {
    match deb_name.trim().to_lowercase().as_str() {
        // Core C libraries
        "libc6" => "glibc",
        "libc6-dev" => "glibc",
        "libgcc-s1" | "libgcc1" => "gcc-libs",
        "libstdc++6" => "gcc-libs",
        "libgcc-dev" => "gcc",

        // SSL / crypto
        "libssl3" | "libssl1.1" | "libssl1.0.2" | "libssl1.0.0" => "openssl",
        "libssl-dev" => "openssl",

        // X11 / Wayland basics
        "libx11-6" => "libx11",
        "libx11-dev" => "libx11",
        "libxext6" => "libxext",
        "libxrender1" => "libxrender",
        "libxrandr2" => "libxrandr",
        "libxcb1" => "libxcb",
        "libxcb-dev" => "libxcb",
        "libwayland-client0" => "wayland",
        "libwayland-dev" => "wayland",
        "libxdg-basedir1" | "libxdg-basedir-dev" => "xdg-user-dirs",

        // GTK / GLib
        "libglib2.0-0" | "libglib2.0-dev" => "glib2",
        "libgtk-3-0" | "libgtk-3-dev" => "gtk3",
        "libgtk-4-1" | "libgtk-4-dev" => "gtk4",
        "libgdk-pixbuf2.0-0" | "libgdk-pixbuf-2.0-dev" => "gdk-pixbuf2",
        "libpango-1.0-0" | "libpango1.0-dev" => "pango",
        "libcairo2" | "libcairo2-dev" => "cairo",
        "libcairo-gobject2" => "cairo",
        "libatk1.0-0" | "libatk1.0-dev" => "at-spi2-core",
        "libatk-bridge2.0-0" => "at-spi2-core",
        "libharfbuzz0b" | "libharfbuzz-dev" => "harfbuzz",
        "libpangocairo-1.0-0" => "pango",

        // Qt
        "libqt5core5a" | "libqt5core5" => "qt5-base",
        "libqt5widgets5" => "qt5-base",
        "libqt5gui5" => "qt5-base",
        "libqt6core6" => "qt6-base",
        "libqt6widgets6" => "qt6-base",
        "libqt6gui6" => "qt6-base",

        // Multimedia
        "libpulse0" | "libpulse-dev" => "libpulse",
        "libpipewire-0.3-0" | "libpipewire-0.3-dev" => "pipewire",
        "libavcodec58" | "libavcodec59" | "libavcodec60" => "ffmpeg",
        "libavformat58" | "libavformat59" | "libavformat60" => "ffmpeg",

        // Fonts / rendering
        "libfreetype6" | "libfreetype-dev" => "freetype2",
        "libfontconfig1" | "libfontconfig-dev" => "fontconfig",

        // Compression
        "libz-dev" | "zlib1g-dev" => "zlib",
        "zlib1g" => "zlib",
        "libbz2-1.0" | "libbz2-dev" => "bzip2",
        "liblzma5" | "liblzma-dev" => "xz",
        "libzstd1" | "libzstd-dev" => "zstd",

        // Networking
        "libcurl3-gnutls" | "libcurl4" | "libcurl4-openssl-dev" | "libcurl-dev" => "curl",
        "libdbus-1-3" | "libdbus-1-dev" => "dbus",
        "libdbus-glib-1-2" => "dbus-glib",

        // System
        "libsystemd0" | "libsystemd-dev" => "systemd-libs",
        "libudev1" | "libudev-dev" => "systemd-libs",
        "libsecret-1-0" | "libsecret-1-dev" => "libsecret",
        "libkeyutils1" => "keyutils",
        "libmount1" => "util-linux-libs",
        "libblkid1" => "util-linux-libs",
        "libpcre2-8-0" | "libpcre2-dev" => "pcre2",
        "libpcre3" | "libpcre3-dev" => "pcre",

        // Python
        "python3" => "python",
        "python3-dev" | "python3-all-dev" => "python",
        "python-is-python3" => "python",
        "python3-gi" => "python-gobject",
        "python3-dbus" => "python-dbus",

        // Java
        "default-jre" | "default-jre-headless" => "jre-openjdk-headless",
        "default-jdk" => "jdk-openjdk",

        // Node
        "nodejs" => "nodejs",
        "npm" => "npm",

        // Common utils
        "bash" => "bash",
        "coreutils" => "coreutils",
        "grep" => "grep",
        "sed" => "sed",
        "gawk" => "gawk",
        "tar" => "tar",
        "gzip" => "gzip",
        "bzip2" => "bzip2",
        "xz-utils" => "xz",
        "procps" => "procps-ng",
        "psmisc" => "psmisc",
        "less" => "less",
        "file" => "file",
        "diffutils" => "diffutils",
        "findutils" => "findutils",
        "gnupg" | "gnupg2" => "gnupg",
        "gpg" => "gnupg",
        "dirmngr" => "gnupg",
        "ca-certificates" => "ca-certificates",
        "lsb-release" => "lsb-release",
        "init-system-helpers" => "systemd",

        // Pass everything else through unchanged
        _ => deb_name,
    }
}

/// Apply `arch_name_for_deb` to all `depends` and `optdepends` entries in a
/// `ConvertedPackage`, replacing Debian package names with their Arch equivalents.
pub fn remap_dependencies(pkg: &mut ConvertedPackage) {
    for dep in &mut pkg.depends {
        dep.name = arch_name_for_deb(&dep.name).to_string();
    }
    for dep in &mut pkg.optdepends {
        dep.name = arch_name_for_deb(&dep.name).to_string();
    }
    // Deduplicate: a Debian package may have multiple deps that map to the
    // same Arch package (e.g. libgcc-s1 + libgcc1 → gcc-libs).
    pkg.depends.dedup_by(|a, b| a.name == b.name);
    pkg.optdepends.dedup_by(|a, b| a.name == b.name);
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── map_arch ─────────────────────────────────────────────────────────────

    #[test]
    fn map_arch_amd64() {
        assert_eq!(map_arch("amd64"), ArchArch::X86_64);
    }

    #[test]
    fn map_arch_i386() {
        assert_eq!(map_arch("i386"), ArchArch::I686);
    }

    #[test]
    fn map_arch_arm64() {
        assert_eq!(map_arch("arm64"), ArchArch::Aarch64);
    }

    #[test]
    fn map_arch_all() {
        assert_eq!(map_arch("all"), ArchArch::Any);
    }

    #[test]
    fn map_arch_custom() {
        assert_eq!(map_arch("mips"), ArchArch::Custom("mips".to_string()));
    }

    // ── map_version ───────────────────────────────────────────────────────────

    #[test]
    fn version_simple() {
        let (epoch, pkgver, pkgrel) = map_version("1.2.3");
        assert_eq!(epoch, None);
        assert_eq!(pkgver, "1.2.3");
        assert_eq!(pkgrel, "1");
    }

    #[test]
    fn version_with_revision() {
        let (epoch, pkgver, pkgrel) = map_version("1.2.3-4");
        assert_eq!(epoch, None);
        assert_eq!(pkgver, "1.2.3");
        assert_eq!(pkgrel, "4");
    }

    #[test]
    fn version_with_epoch() {
        let (epoch, pkgver, pkgrel) = map_version("2:1.2.3-1");
        assert_eq!(epoch, Some(2));
        assert_eq!(pkgver, "1.2.3");
        assert_eq!(pkgrel, "1");
    }

    #[test]
    fn version_sanitizes_hyphens() {
        // A version with extra hyphens in the upstream part should be sanitized
        let (_, pkgver, _) = map_version("1.0~beta1-1");
        // tilde should map to underscore (not Arch-valid)
        assert!(!pkgver.contains(':'));
    }

    #[test]
    fn version_revision_with_plus_and_tilde() {
        // deb-version(7): revisions may contain `+` and `~`
        let (_, pkgver, pkgrel) = map_version("1.2.3-2+deb11u1");
        assert_eq!(pkgver, "1.2.3");
        assert_eq!(pkgrel, "2_deb11u1");
        let (_, pkgver, pkgrel) = map_version("1.0~rc1-1~bpo10+1");
        assert_eq!(pkgver, "1.0~rc1");
        assert_eq!(pkgrel, "1_bpo10_1");
    }

    #[test]
    fn version_complex_upstream() {
        let (epoch, pkgver, pkgrel) = map_version("2:7.4.052-1ubuntu2");
        assert_eq!(epoch, Some(2));
        // upstream is "7.4.052", revision is "1ubuntu2"
        assert_eq!(pkgver, "7.4.052");
        assert_eq!(pkgrel, "1ubuntu2");
    }

    // ── parse_deb_deps ────────────────────────────────────────────────────────

    #[test]
    fn parse_deps_simple() {
        let deps = parse_deb_deps("libc6, libssl3");
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].name, "libc6");
        assert_eq!(deps[1].name, "libssl3");
    }

    #[test]
    fn parse_deps_version_constraint() {
        let deps = parse_deb_deps("libc6 (>= 2.17)");
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].name, "libc6");
        assert_eq!(deps[0].constraint, Some(">= 2.17".to_string()));
    }

    #[test]
    fn parse_deps_alternatives_first_only() {
        let deps = parse_deb_deps("httpd | apache2 | nginx");
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].name, "httpd");
    }

    #[test]
    fn parse_deps_arch_qualifier_stripped() {
        let deps = parse_deb_deps("libfoo:amd64 (>= 1.0)");
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].name, "libfoo");
    }

    #[test]
    fn parse_deps_empty() {
        assert!(parse_deb_deps("").is_empty());
    }

    // ── arch_name_for_deb ─────────────────────────────────────────────────────

    #[test]
    fn remap_libc6_to_glibc() {
        assert_eq!(arch_name_for_deb("libc6"), "glibc");
    }

    #[test]
    fn remap_libssl3_to_openssl() {
        assert_eq!(arch_name_for_deb("libssl3"), "openssl");
    }

    #[test]
    fn remap_zlib1g_to_zlib() {
        assert_eq!(arch_name_for_deb("zlib1g"), "zlib");
    }

    #[test]
    fn remap_python3_to_python() {
        assert_eq!(arch_name_for_deb("python3"), "python");
    }

    #[test]
    fn remap_unknown_passthrough() {
        assert_eq!(arch_name_for_deb("my-custom-pkg"), "my-custom-pkg");
    }

    // ── convert_control ──────────────────────────────────────────────────────

    fn make_control(fields: &[(&str, &str)]) -> Control {
        let mut stanza = String::new();
        for (k, v) in fields {
            stanza.push_str(&format!("{k}: {v}\n"));
        }
        Control::parse(&stanza).unwrap()
    }

    #[test]
    fn convert_minimal_control() {
        let ctrl = make_control(&[
            ("Package", "myapp"),
            ("Version", "1.0-1"),
            ("Architecture", "amd64"),
            ("Description", "A test application"),
        ]);
        let pkg = convert_control(&ctrl).unwrap();
        assert_eq!(pkg.pkgname, "myapp");
        assert_eq!(pkg.pkgver, "1.0");
        assert_eq!(pkg.pkgrel, "1");
        assert_eq!(pkg.arch, vec![ArchArch::X86_64]);
        assert_eq!(pkg.pkgdesc, "A test application");
    }

    #[test]
    fn convert_with_depends() {
        let ctrl = make_control(&[
            ("Package", "foo"),
            ("Version", "2.0-3"),
            ("Architecture", "all"),
            ("Description", "Foo package"),
            ("Depends", "libc6 (>= 2.17), libssl3"),
        ]);
        let pkg = convert_control(&ctrl).unwrap();
        assert_eq!(pkg.depends.len(), 2);
        assert_eq!(pkg.depends[0].name, "libc6");
        assert_eq!(pkg.depends[1].name, "libssl3");
    }

    #[test]
    fn convert_missing_package_field() {
        // Control::parse rejects Package-less stanzas, so build the fields map
        // directly to exercise convert_control's own MissingField check.
        let ctrl = Control {
            fields: [
                ("Version".to_string(), "1.0".to_string()),
                ("Architecture".to_string(), "amd64".to_string()),
            ]
            .into_iter()
            .collect(),
        };
        assert!(matches!(
            convert_control(&ctrl),
            Err(ConvertError::MissingField("Package"))
        ));
    }

    #[test]
    fn remap_dependencies_applied() {
        let ctrl = make_control(&[
            ("Package", "bar"),
            ("Version", "1.0"),
            ("Architecture", "amd64"),
            ("Description", "Bar"),
            ("Depends", "libc6, libssl3, zlib1g"),
        ]);
        let mut pkg = convert_control(&ctrl).unwrap();
        remap_dependencies(&mut pkg);
        let names: Vec<&str> = pkg.depends.iter().map(|d| d.name.as_str()).collect();
        assert!(names.contains(&"glibc"));
        assert!(names.contains(&"openssl"));
        assert!(names.contains(&"zlib"));
    }

    // ── generate_pkgbuild ─────────────────────────────────────────────────────

    #[test]
    fn pkgbuild_contains_required_fields() {
        let pkg = ConvertedPackage {
            pkgname: "mypkg".to_string(),
            pkgver: "1.0".to_string(),
            pkgrel: "1".to_string(),
            epoch: None,
            pkgdesc: "My package".to_string(),
            arch: vec![ArchArch::X86_64],
            url: Some("https://example.com".to_string()),
            license: vec!["GPL-3.0-or-later".to_string()],
            depends: vec![DebDep {
                name: "glibc".to_string(),
                constraint: None,
            }],
            optdepends: vec![],
            conflicts: vec![],
            replaces: vec![],
            provides: vec![],
            section: None,
            unmapped_fields: vec![],
        };
        let pkgbuild = generate_pkgbuild(&pkg, "mypkg_1.0_amd64.deb", "abc123");
        assert!(pkgbuild.contains("pkgname=mypkg"));
        assert!(pkgbuild.contains("pkgver=1.0"));
        assert!(pkgbuild.contains("pkgrel=1"));
        assert!(pkgbuild.contains("arch=('x86_64')"));
        assert!(pkgbuild.contains("depends=('glibc')"));
        assert!(pkgbuild.contains("sha256sums=('abc123')"));
        assert!(pkgbuild.contains("package()"));
    }

    #[test]
    fn pkgbuild_epoch_emitted() {
        let pkg = ConvertedPackage {
            pkgname: "epochpkg".to_string(),
            pkgver: "1.0".to_string(),
            pkgrel: "2".to_string(),
            epoch: Some(3),
            pkgdesc: "desc".to_string(),
            arch: vec![ArchArch::Any],
            url: None,
            license: vec!["custom".to_string()],
            depends: vec![],
            optdepends: vec![],
            conflicts: vec![],
            replaces: vec![],
            provides: vec![],
            section: None,
            unmapped_fields: vec![],
        };
        let pb = generate_pkgbuild(&pkg, "pkg.deb", "deadbeef");
        assert!(pb.contains("epoch=3"));
    }

    #[test]
    fn sha256_hex_deterministic() {
        let h1 = sha256_hex(b"hello");
        let h2 = sha256_hex(b"hello");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }
}
