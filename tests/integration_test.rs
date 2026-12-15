// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_sigmaos-equivs")
}

fn fresh_temp_dir(label: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sigmaos-equivs-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).expect("create temp dir");
    d
}

#[test]
fn build_with_multi_arch_and_postinst_produces_deb_aaa() {
    // Arrange
    let d = fresh_temp_dir("build");
    let ctrl = d.join("control");
    let postinst = d.join("postinst");
    let out_deb = d.join("out.deb");
    fs::write(
        &ctrl,
        "Package: sigmaos-meta-test\nVersion: 1.0-1\nArchitecture: all\nMulti-Arch: foreign\nMaintainer: SigmaOS <dev@sigmaos.local>\nDescription: test metapackage\n",
    )
    .unwrap();
    fs::write(&postinst, "#!/bin/sh\nexit 0\n").unwrap();

    // Act
    let out = Command::new(bin_path())
        .args([
            "build",
            ctrl.to_str().unwrap(),
            "-o",
            out_deb.to_str().unwrap(),
            "--postinst",
            postinst.to_str().unwrap(),
        ])
        .output()
        .expect("spawn sigmaos-equivs");

    // Assert
    assert!(out.status.success());
    let bytes = fs::read(&out_deb).unwrap();
    assert!(bytes.starts_with(b"!<arch>\n"));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn check_invalid_multi_arch_fails_on_purpose_aaa() {
    // Arrange
    let d = fresh_temp_dir("badma");
    let ctrl = d.join("control");
    fs::write(
        &ctrl,
        "Package: sigmaos-meta-bad\nVersion: 1.0-1\nMulti-Arch: invalid\nMaintainer: SigmaOS <dev@sigmaos.local>\nDescription: bad\n",
    )
    .unwrap();

    // Act
    let out = Command::new(bin_path())
        .args(["check", ctrl.to_str().unwrap()])
        .output()
        .expect("spawn sigmaos-equivs");

    // Assert
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Multi-Arch"));
    let _ = fs::remove_dir_all(&d);
}
