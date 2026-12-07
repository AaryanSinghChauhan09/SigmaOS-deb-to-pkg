// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-deb-to-pkg — convert a .deb binary package to an Arch PKGBUILD.
//!
//! Usage:
//!   sigmaos-deb-to-pkg <file.deb>              # print PKGBUILD to stdout
//!   sigmaos-deb-to-pkg info <file.deb>         # print converted metadata
//!   sigmaos-deb-to-pkg --output DIR <file.deb> # write PKGBUILD to DIR/PKGBUILD

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process;

use sigmaos_deb_to_pkg::{convert_deb, remap_dependencies};

fn usage() -> ! {
    eprintln!("sigmaos-deb-to-pkg — convert a Debian .deb package to an Arch PKGBUILD");
    eprintln!();
    eprintln!("USAGE:");
    eprintln!("  sigmaos-deb-to-pkg <file.deb>");
    eprintln!("  sigmaos-deb-to-pkg info <file.deb>");
    eprintln!("  sigmaos-deb-to-pkg --output <DIR> <file.deb>");
    eprintln!();
    eprintln!("COMMANDS:");
    eprintln!("  (default)         Print the generated PKGBUILD to stdout");
    eprintln!("  info              Print converted package metadata summary");
    eprintln!("  --output DIR      Write PKGBUILD into DIR/PKGBUILD");
    eprintln!();
    eprintln!("EXAMPLES:");
    eprintln!("  sigmaos-deb-to-pkg curl_7.88_amd64.deb");
    eprintln!("  sigmaos-deb-to-pkg --output /tmp/curl-pkg curl_7.88_amd64.deb");
    eprintln!("  sigmaos-deb-to-pkg info myapp_1.0_amd64.deb");
    process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.as_slice() {
        [] => usage(),

        [flag] if flag == "--help" || flag == "-h" => usage(),

        // sigmaos-deb-to-pkg info <file.deb>
        [cmd, deb_path] if cmd == "info" => {
            run_info(deb_path);
        }

        // sigmaos-deb-to-pkg --output DIR <file.deb>
        [flag, out_dir, deb_path] if flag == "--output" || flag == "-o" => {
            run_output(deb_path, out_dir);
        }

        // sigmaos-deb-to-pkg <file.deb>
        [deb_path] => {
            run_print(deb_path);
        }

        _ => usage(),
    }
}

fn load_and_convert(deb_path: &str) -> (sigmaos_deb_to_pkg::ConvertedPackage, String) {
    let bytes = fs::read(deb_path).unwrap_or_else(|e| {
        eprintln!("error: cannot read {deb_path}: {e}");
        process::exit(1);
    });
    let (mut pkg, pkgbuild) = convert_deb(&bytes, deb_path).unwrap_or_else(|e| {
        eprintln!("error: conversion failed: {e}");
        process::exit(1);
    });
    remap_dependencies(&mut pkg);
    (pkg, pkgbuild)
}

fn run_print(deb_path: &str) {
    let (pkg, _) = load_and_convert(deb_path);
    // Regenerate with remapped deps
    let checksum = {
        let bytes = fs::read(deb_path).unwrap();
        sigmaos_deb_to_pkg::sha256_hex(&bytes)
    };
    let pkgbuild = sigmaos_deb_to_pkg::generate_pkgbuild(&pkg, deb_path, &checksum);
    print!("{pkgbuild}");
}

fn run_info(deb_path: &str) {
    let (pkg, _) = load_and_convert(deb_path);

    println!("Package:      {}", pkg.pkgname);
    if let Some(e) = pkg.epoch {
        println!("Epoch:        {e}");
    }
    println!("Version:      {}-{}", pkg.pkgver, pkg.pkgrel);
    println!(
        "Architecture: {}",
        pkg.arch
            .iter()
            .map(|a| a.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("Description:  {}", pkg.pkgdesc);
    if let Some(ref u) = pkg.url {
        println!("URL:          {u}");
    }
    println!("License:      {}", pkg.license.join(", "));
    if !pkg.depends.is_empty() {
        let deps: Vec<String> = pkg.depends.iter().map(|d| d.name.clone()).collect();
        println!("Depends:      {}", deps.join(", "));
    }
    if !pkg.optdepends.is_empty() {
        let odeps: Vec<String> = pkg.optdepends.iter().map(|d| d.name.clone()).collect();
        println!("OptDepends:   {}", odeps.join(", "));
    }
    if !pkg.conflicts.is_empty() {
        println!("Conflicts:    {}", pkg.conflicts.join(", "));
    }
    if !pkg.replaces.is_empty() {
        println!("Replaces:     {}", pkg.replaces.join(", "));
    }
    if !pkg.provides.is_empty() {
        println!("Provides:     {}", pkg.provides.join(", "));
    }
    if !pkg.unmapped_fields.is_empty() {
        println!("Unmapped fields ({}):", pkg.unmapped_fields.len());
        for (k, v) in &pkg.unmapped_fields {
            println!("  {k}: {v}");
        }
    }
}

fn run_output(deb_path: &str, out_dir: &str) {
    let dir = PathBuf::from(out_dir);
    fs::create_dir_all(&dir).unwrap_or_else(|e| {
        eprintln!("error: cannot create output directory {out_dir}: {e}");
        process::exit(1);
    });

    let (pkg, _) = load_and_convert(deb_path);
    let bytes = fs::read(deb_path).unwrap();
    let checksum = sigmaos_deb_to_pkg::sha256_hex(&bytes);
    let pkgbuild = sigmaos_deb_to_pkg::generate_pkgbuild(&pkg, deb_path, &checksum);

    let pkgbuild_path = dir.join("PKGBUILD");
    fs::write(&pkgbuild_path, &pkgbuild).unwrap_or_else(|e| {
        eprintln!("error: cannot write PKGBUILD: {e}");
        process::exit(1);
    });

    eprintln!("Wrote PKGBUILD to {}", pkgbuild_path.display());
    eprintln!("Package: {} {}-{}", pkg.pkgname, pkg.pkgver, pkg.pkgrel);
    eprintln!("Run 'makepkg -si' in {} to build and install.", out_dir);
}
