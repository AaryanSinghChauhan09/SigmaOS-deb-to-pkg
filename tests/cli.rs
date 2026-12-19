// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use std::process::Command;

#[test]
fn help_prints_usage_and_succeeds() {
    // Arrange
    let bin = env!("CARGO_BIN_EXE_sigmaos-deb-to-pkg");

    // Act
    let out = Command::new(bin).arg("--help").output().expect("spawn bin");

    // Assert
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("sigmaos-deb-to-pkg"), "stdout={stdout}");
}

#[test]
fn no_args_exits_with_code_2() {
    // Arrange
    let bin = env!("CARGO_BIN_EXE_sigmaos-deb-to-pkg");

    // Act
    let out = Command::new(bin).output().expect("spawn bin");

    // Assert
    assert_eq!(out.status.code(), Some(2));
    assert!(!out.stderr.is_empty());
}

#[test]
fn missing_deb_file_fails_fast() {
    // Arrange
    let bin = env!("CARGO_BIN_EXE_sigmaos-deb-to-pkg");

    // Act
    let out = Command::new(bin)
        .arg("/nonexistent/sigmaos-test-missing.deb")
        .output()
        .expect("spawn bin");

    // Assert
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("cannot read"), "stderr={stderr}");
}
