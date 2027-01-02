mod apt;
mod package;
mod pages;
use anyhow::{Context, Result, bail, ensure};
use std::{env, path::Path, process::Command};
fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("starting {cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} returned {status}");
    Ok(())
}
fn cargo(args: &[&str]) -> Result<()> {
    run(Command::new("cargo").args(args))
}
fn ci() -> Result<()> {
    check_phantom()?;
    cargo(&["fmt", "--all", "--check"])?;
    cargo(&[
        "clippy",
        "--workspace",
        "--locked",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ])?;
    cargo(&["test", "--workspace", "--locked"])?;
    for feature in ["", "dicom", "fake", "process", "nifti", "cli"] {
        cargo(&[
            "check",
            "--locked",
            "-p",
            "ct",
            "--no-default-features",
            "--features",
            feature,
        ])?;
    }
    cargo(&["run", "--locked", "-p", "ct", "--", "fake", "--help"])
}
fn main() -> Result<()> {
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())?;
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["ci"] => ci(),
        ["site"] => pages::build(),
        ["export-pages"] => {
            pages::build()?;
            pages::export()
        }
        ["github-pages"] => pages::publish(),
        ["apt-repo"] => apt::publish_local(),
        #[cfg(feature = "apt-test")]
        ["test-apt"] => apt::test(true),
        #[cfg(feature = "apt-test")]
        ["test-apt", "--sign-only"] => apt::test(false),
        ["package", "manifests"] => package::manifests(),
        ["package", "crates"] => package::crates(),
        ["package", "debs"] => package::debs_from_release(),
        ["windows-packages"] => {
            package::windows_packages(Path::new(package::DIST), Path::new("target/windows"))
        }
        ["catalog", source] => package::catalog(source),
        ["review-chocolatey", version] => package::review_chocolatey(version, false),
        ["scan-windows", version] => package::review_chocolatey(version, true),
        ["test-installed"] => package::smoke_test(Path::new("ct")),
        ["homebrew-local"] => package::homebrew_local(),
        ["publish-tap"] => package::publish_tap(),
        ["package", key] => package::build(key),
        ["test-packages"] => package::verify(),
        ["release-build", key] => package::release_build(key),
        ["publish-release"] => package::publish(),
        _ => bail!(
            "usage: cargo xtask ci | site | export-pages | github-pages | homebrew-local | publish-tap | package KEY | package manifests | test-packages | windows-packages | review-chocolatey VERSION | catalog SOURCE | test-installed | apt-repo | test-apt [--sign-only]"
        ),
    }
}

fn check_phantom() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("sample.nii");
    run(Command::new("cargo")
        .args([
            "run",
            "--locked",
            "-p",
            "ct",
            "--",
            "fake",
            "--seed",
            "42",
            "--shape",
            "128,128,41",
            "-o",
        ])
        .arg(&out))?;
    let raw = std::fs::read("ct-rust.github.io/static/phantom.i16")?;
    let nii = std::fs::read(out)?;
    ensure!(raw.len() == 2 * 128 * 128 * 41 && nii.len() == 352 + 2 * raw.len());
    for (expected, actual) in raw
        .as_chunks::<2>()
        .0
        .iter()
        .zip(nii[352..].as_chunks::<4>().0)
    {
        ensure!(
            f32::from(i16::from_le_bytes(*expected)) == f32::from_le_bytes(*actual),
            "viewer phantom differs from CLI"
        );
    }
    Ok(())
}
