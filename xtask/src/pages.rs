//! Export just the tracked documentation sources into a standalone Pages repo.
use crate::run;
use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};
const SITE: &str = "ct-rust.github.io";
const REPO: &str = "ct-rust/ct-rust.github.io";
const DEST: &str = "target/ct-rust.github.io";

pub fn build() -> Result<()> {
    for args in [
        &["install", "--frozen-lockfile"][..],
        &["check"],
        &["build"],
    ] {
        run(
            Command::new(if cfg!(windows) { "pnpm.cmd" } else { "pnpm" })
                .current_dir(SITE)
                .args(args),
        )?;
    }
    Ok(())
}
fn git(dir: &str) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    cmd
}
fn files(dir: &str) -> Result<Vec<String>> {
    let result = git(dir).args(["ls-files", "-z", "--", "."]).output()?;
    ensure!(
        result.status.success(),
        "could not list tracked files in {dir}"
    );
    Ok(String::from_utf8(result.stdout)?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect())
}
pub fn export() -> Result<()> {
    let dest = Path::new(DEST);
    if !dest.join(".git").is_dir() {
        run(Command::new("git").args(["init", "-b", "main", DEST]))?;
    }
    let status = git(DEST).args(["status", "--porcelain"]).output()?;
    ensure!(
        status.status.success() && status.stdout.is_empty(),
        "save local changes in {DEST} before exporting"
    );
    let sources = files(SITE)?;
    ensure!(
        sources.iter().any(|s| s == "package.json"),
        "expected tracked site sources"
    );
    for name in files(DEST)? {
        if !sources.contains(&name)
            && ["src/", "static/", "tests/", ".github/"]
                .iter()
                .any(|p| name.starts_with(p))
        {
            fs::remove_file(dest.join(name))?;
        }
    }
    for name in sources {
        let src = Path::new(SITE).join(&name);
        let out = dest.join(&name);
        ensure!(
            src.symlink_metadata()?.is_file() && !out.is_symlink(),
            "expected regular site file {name}"
        );
        fs::create_dir_all(out.parent().unwrap())?;
        fs::copy(src, out)?;
    }
    run(git(DEST).args(["add", "-A"]))?;
    if git(DEST)
        .args(["diff", "--cached", "--quiet"])
        .status()?
        .code()
        == Some(1)
    {
        run(git(DEST).args([
            "commit",
            "-m",
            "Export CT Rust documentation and interactive phantom",
        ]))?;
    }
    let bundle = format!("../{SITE}.bundle");
    run(git(DEST).args(["bundle", "create", &bundle, "main", "HEAD"]))?;
    run(git(DEST).args(["bundle", "verify", &bundle]))
}
pub fn publish() -> Result<()> {
    build()?;
    if !Command::new("gh")
        .args(["repo", "view", REPO])
        .status()?
        .success()
    {
        run(Command::new("gh").args([
            "repo",
            "create",
            REPO,
            "--public",
            "--description",
            "Computed tomography tools for Rust",
        ]))?;
    }
    if !Path::new(DEST).join(".git").is_dir() {
        run(Command::new("gh").args(["repo", "clone", REPO, DEST]))?;
        run(git(DEST).args(["branch", "-M", "main"]))?;
    }
    export()?;
    run(git(DEST).args(["push", &format!("git@github.com:{REPO}.git"), "HEAD:main"]))?;
    let endpoint = format!("repos/{REPO}/pages");
    if !Command::new("gh")
        .args(["api", &endpoint])
        .status()?
        .success()
    {
        run(Command::new("gh").args([
            "api",
            "--method",
            "POST",
            &endpoint,
            "-f",
            "build_type=workflow",
        ]))?;
        run(Command::new("gh").args([
            "workflow",
            "run",
            "deploy.yml",
            "--repo",
            REPO,
            "--ref",
            "main",
        ]))?;
    }
    Ok(())
}
