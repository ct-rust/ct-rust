//! Reproducible archives and release metadata.
use anyhow::{Context, Result, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::Path,
    process::Command,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DIST: &str = "target/dist";
pub const ARCHES: [&str; 2] = ["amd64", "arm64"];
const CRATES: [&str; 7] = [
    "ct-core",
    "ct-fake",
    "ct-dicom",
    "ct-process",
    "ct-nifti",
    "ct-cli",
    "ct",
];
const LICENSE: &[u8] = include_bytes!("../../LICENSE.md");
const WINDOWS: &str = "x86_64-pc-windows-gnu";
const TARGETS: [(&str, &str); 5] = [
    ("mac_arm", "aarch64-apple-darwin"),
    ("mac_intel", "x86_64-apple-darwin"),
    ("linux_arm", "aarch64-unknown-linux-musl"),
    ("linux_intel", "x86_64-unknown-linux-musl"),
    ("windows", WINDOWS),
];
fn base() -> String {
    format!("https://github.com/ct-rust/ct-rust/releases/download/ct-v{VERSION}")
}
pub fn digest(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}
fn archive(target: &str) -> String {
    let ext = if target.contains("windows") {
        "zip"
    } else {
        "tar.gz"
    };
    format!("ct-{VERSION}-{target}.{ext}")
}
pub fn deb_name(arch: &str) -> String {
    format!("ct_{VERSION}_{arch}.deb")
}
fn template(name: &str) -> Result<String> {
    Ok(fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../packaging")
            .join(name),
    )?
    .replace("\r\n", "\n")
    .replace("$version", VERSION))
}
pub fn control(arch: &str) -> Result<String> {
    Ok(template("apt/control.in")?.replace("$arch", arch))
}

fn tarball(files: &[(&str, &[u8], u32)]) -> Result<Vec<u8>> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    let mut directories = std::collections::BTreeSet::new();
    for &(name, bytes, mode) in files {
        // dpkg unpacks entries in order and needs explicit parent directories.
        for (end, _) in name.match_indices('/') {
            let dir = &name[..=end];
            if directories.insert(dir) {
                let mut h = tar::Header::new_ustar();
                h.set_entry_type(tar::EntryType::Directory);
                h.set_size(0);
                h.set_mode(0o755);
                h.set_uid(0);
                h.set_gid(0);
                h.set_mtime(0);
                tar.append_data(&mut h, dir, std::io::empty())?;
            }
        }
        let mut h = tar::Header::new_ustar();
        h.set_size(bytes.len() as u64);
        h.set_mode(mode);
        h.set_uid(0);
        h.set_gid(0);
        h.set_mtime(0);
        tar.append_data(&mut h, name, bytes)?;
    }
    Ok(tar.into_inner()?.finish()?)
}
fn deb(arch: &str, binary: &[u8]) -> Result<Vec<u8>> {
    let mut builder = ar::Builder::new(Vec::new());
    let metadata = tarball(&[("control", control(arch)?.as_bytes(), 0o644)])?;
    let data = tarball(&[
        ("usr/bin/ct", binary, 0o755),
        ("usr/share/doc/ct/copyright", LICENSE, 0o644),
    ])?;
    for (name, bytes) in [
        ("debian-binary", &b"2.0\n"[..]),
        ("control.tar.gz", &metadata),
        ("data.tar.gz", &data),
    ] {
        let mut h = ar::Header::new(name.as_bytes().to_vec(), bytes.len() as u64);
        h.set_mode(0o100644);
        builder.append(&h, bytes)?;
    }
    Ok(builder.into_inner()?)
}
fn zip_bytes(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(name, b) in files {
        zip.start_file(
            name,
            // Keep the ZIP platform field identical on Windows and cross-build hosts.
            SimpleFileOptions::default()
                .system(zip::System::Dos)
                .compression_method(zip::CompressionMethod::Deflated),
        )?;
        zip.write_all(b)?;
    }
    Ok(zip.finish()?.into_inner())
}
fn nupkg(binary: &[u8]) -> Result<Vec<u8>> {
    let archive = archive(WINDOWS);
    let verification = format!(
        "1. Download the official Windows x64 archive from {}/{archive}\n\
         2. Extract ct.exe and run Get-FileHash .\\ct.exe -Algorithm SHA256 in PowerShell.\n\
         3. Run the same command on tools\\ct.exe in this package.\n\
         Both SHA-256 hashes should be {}\n",
        base(),
        digest(binary)
    );
    zip_bytes(&[
        (
            "_rels/.rels",
            template("chocolatey/relationships.xml")?.as_bytes(),
        ),
        (
            "[Content_Types].xml",
            template("chocolatey/content-types.xml")?.as_bytes(),
        ),
        (
            "package/services/metadata/core-properties/nuget.psmdcp",
            template("chocolatey/properties.xml.in")?.as_bytes(),
        ),
        ("ct.nuspec", template("chocolatey/ct.nuspec.in")?.as_bytes()),
        ("tools/ct.exe", binary),
        (
            "tools/LICENSE.txt",
            std::str::from_utf8(LICENSE)?
                .replace("\r\n", "\n")
                .as_bytes(),
        ),
        ("tools/VERIFICATION.txt", verification.as_bytes()),
    ])
}

fn check_chocolatey(pkg: &[u8], exe: &[u8]) -> Result<()> {
    ensure!(
        unzip(pkg, "tools/ct.exe")? == exe,
        "Chocolatey executable differs from the Windows ZIP"
    );
    ensure!(
        String::from_utf8(unzip(pkg, "tools/VERIFICATION.txt")?)?.contains(&digest(exe)),
        "Chocolatey verification instructions have the wrong digest"
    );
    // The immutable ct-v0.1.1 asset predates the community metadata. Accept
    // those exact bytes only. Check the entire archive for any rebuild so
    // unexpected executable files and install hooks cannot go unnoticed.
    const RELEASE_011: &str = "8024615aac91921e0946c593df6ed7e041079d3d0cdb20cfdfb3c16810cf34f3";
    ensure!(
        (VERSION == "0.1.1" && digest(pkg) == RELEASE_011) || pkg == nupkg(exe)?,
        "Chocolatey archive differs from the expected package"
    );
    Ok(())
}

pub fn build(key: &str) -> Result<()> {
    let dir = Path::new(DIST);
    fs::create_dir_all(dir)?;
    let (_, target) = TARGETS
        .iter()
        .find(|(k, _)| *k == key)
        .context("expected mac_arm, mac_intel, linux_arm, linux_intel or windows")?;
    let exe = if key == "windows" { "ct.exe" } else { "ct" };
    let path = format!("target/{target}/release/{exe}");
    let binary = fs::read(&path).with_context(|| format!("build {path} first"))?;
    let name = archive(target);
    if key == "windows" {
        fs::write(
            dir.join(&name),
            zip_bytes(&[("ct.exe", &binary), ("LICENSE.md", LICENSE)])?,
        )?;
        fs::write(dir.join(format!("ct.{VERSION}.nupkg")), nupkg(&binary)?)?;
    } else {
        fs::write(
            dir.join(name),
            tarball(&[("ct", &binary, 0o755), ("LICENSE.md", LICENSE, 0o644)])?,
        )?;
        if key.starts_with("linux") {
            let arch = if key == "linux_arm" { "arm64" } else { "amd64" };
            fs::write(dir.join(deb_name(arch)), deb(arch, &binary)?)?;
        }
    }
    Ok(())
}
/// Make both community submissions from a single, checksummed release asset.
pub fn windows_packages(dir: &Path, out: &Path) -> Result<()> {
    let name = archive(WINDOWS);
    let bytes = fs::read(dir.join(&name))?;
    let hash = digest(&bytes);
    let sums = fs::read_to_string(dir.join("SHA256SUMS"))?;
    let expected = format!("{hash}  {name}");
    ensure!(
        sums.lines().any(|line| line == expected),
        "checksum mismatch for {name}"
    );
    let exe = unzip(&bytes, "ct.exe")?;
    let offset = u32::from_le_bytes(
        exe.get(60..64)
            .context("truncated DOS header")?
            .try_into()?,
    ) as usize;
    ensure!(
        exe.starts_with(b"MZ")
            && exe
                .get(offset..)
                .is_some_and(|pe| pe.starts_with(b"PE\0\0\x64\x86")),
        "expected a Windows x64 executable"
    );
    let pkg = nupkg(&exe)?;
    check_chocolatey(&pkg, &exe)?;
    eprintln!("ct.{VERSION}.nupkg SHA-256 {}", digest(&pkg));
    let choco = out.join("chocolatey");
    fs::create_dir_all(&choco)?;
    fs::write(choco.join(format!("ct.{VERSION}.nupkg")), pkg)?;

    let manifests = out.join("winget/manifests/c/ct-rust/ct").join(VERSION);
    fs::create_dir_all(&manifests)?;
    for suffix in ["", ".installer", ".locale.en-US"] {
        let file = format!("ct-rust.ct{suffix}.yaml");
        let text = template(&format!("winget/{file}.in"))?
            .replace("$base", &base())
            .replace("$windows", &name)
            .replace("$hash", &hash.to_ascii_uppercase());
        ensure!(
            !text.replace("$schema=", "").contains('$'),
            "unresolved placeholder in {file}"
        );
        fs::write(manifests.join(file), text)?;
    }
    println!("{}", manifests.display());
    Ok(())
}

/// Inspect public moderation evidence without installing the package.
pub fn review_chocolatey(version: &str, scan: bool) -> Result<()> {
    ensure!(version == VERSION || version == "0.1.1", "unknown release");
    let download = |url: &str| -> Result<Vec<u8>> {
        let response = Command::new("curl")
            .args([
                "--proto",
                "=https",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--max-time",
                "45",
                "--max-filesize",
                "33554432",
                url,
            ])
            .output()?;
        ensure!(
            response.status.success(),
            "download failed for {url}: {}",
            String::from_utf8_lossy(&response.stderr)
        );
        Ok(response.stdout)
    };
    let release = format!("https://github.com/ct-rust/ct-rust/releases/download/ct-v{version}");
    // The first community submission differed from the original NuGet
    // archive. Check that exact submission in both review modes.
    let submitted = version == "0.1.1" || !scan;
    let package_url = if submitted {
        format!("https://community.chocolatey.org/api/v2/package/ct/{version}")
    } else {
        format!("{release}/ct.{version}.nupkg")
    };
    if submitted {
        let page = format!("https://community.chocolatey.org/packages/ct/{version}");
        match download(&page) {
            Ok(html) => {
                // Only print short, printable excerpts from the public scan panel.
                let html = String::from_utf8_lossy(&html);
                let mut context: usize = 0;
                let panel = html.lines().filter(|line| {
                    let lower = line.to_ascii_lowercase();
                    if lower.contains("scan testing resulted")
                        || lower.contains("automated virus scanning")
                    {
                        context = 9;
                    }
                    context = context.saturating_sub(1);
                    context > 0
                        || [
                            "virustotal",
                            "virus scan",
                            "positives",
                            "ct.exe",
                            "flagged",
                            "awaiting moderation",
                            "waiting for maintainer",
                            "action required",
                        ]
                        .iter()
                        .any(|key| lower.contains(key))
                });
                for line in panel.take(50) {
                    let excerpt: String = line
                        .trim()
                        .chars()
                        .filter(|c| c.is_ascii_graphic() || *c == ' ')
                        .take(480)
                        .collect();
                    println!("Package page | {excerpt}");
                }
            }
            Err(err) => eprintln!("Scan panel unavailable: {err}"),
        }
    }
    let feed = download(&package_url)?;
    let name = format!("ct-{version}-{WINDOWS}.zip");
    let zip = download(&format!("{release}/{name}"))?;
    let checksums = String::from_utf8(download(&format!("{release}/SHA256SUMS"))?)?;
    let zip_hash = digest(&zip);
    let package_hash = digest(&feed);
    println!("Windows ZIP SHA-256 {zip_hash}");
    println!("{package_url} SHA-256 {package_hash}");
    ensure!(
        checksums
            .lines()
            .any(|s| s == format!("{zip_hash}  {name}")),
        "ZIP digest mismatch"
    );
    // The 0.1.1 community package postdates the release metadata. Pin the
    // exact Windows-tested archive from Actions run 53304009256.
    if version == "0.1.1" {
        ensure!(
            package_hash == "f3a0619d10f3f892c8b3664bd88c0cf50ed61cca591f212aa200917ce9474a6b",
            "feed differs from the submitted archive"
        );
    } else {
        ensure!(
            checksums
                .lines()
                .any(|s| s == format!("{package_hash}  ct.{version}.nupkg")),
            "package differs from the release archive"
        );
    }
    let exe = unzip(&zip, "ct.exe")?;
    ensure!(unzip(&feed, "tools/ct.exe")? == exe, "executable mismatch");
    println!("Identical ct.exe SHA-256 {}", digest(&exe));
    println!("This verifies file identity only. Review the scanner findings separately.");
    if scan {
        let dir = tempfile::tempdir()?;
        let files = [("ct.exe", &exe), ("ct.nupkg", &feed), ("ct.zip", &zip)];
        for (name, bytes) in files {
            fs::write(dir.path().join(name), bytes)?;
        }
        let defender = Path::new(&std::env::var_os("ProgramFiles").context("requires Windows")?)
            .join("Windows Defender/MpCmdRun.exe");
        crate::run(
            Command::new(defender)
                .args(["-Scan", "-ScanType", "3", "-File"])
                .arg(dir.path()),
        )?;
        for (name, bytes) in files {
            ensure!(
                fs::read(dir.path().join(name))? == *bytes,
                "file changed during scan: {name}"
            );
        }
    }
    Ok(())
}

/// Repackage published Linux binaries without recompiling or changing them.
pub fn debs_from_release() -> Result<()> {
    let dir = Path::new(DIST);
    let sums = fs::read_to_string(dir.join("SHA256SUMS"))?;
    let mut packages = Vec::new();
    for (arch, target) in [
        ("amd64", "x86_64-unknown-linux-musl"),
        ("arm64", "aarch64-unknown-linux-musl"),
    ] {
        let name = archive(target);
        let bytes = fs::read(dir.join(&name))?;
        let line = format!("{}  {name}", digest(&bytes));
        ensure!(
            sums.lines().any(|s| s == line),
            "checksum mismatch for {name}"
        );
        let binary = untar(&bytes, "ct", 0o755)?;
        let package = deb(arch, &binary)?;
        ensure!(check_deb(&package, arch)? == binary);
        packages.push((deb_name(arch), package));
    }
    let mut checksums = String::new();
    for (name, bytes) in packages {
        checksums.push_str(&format!("{}  {name}\n", digest(&bytes)));
        fs::write(dir.join(name), bytes)?;
    }
    fs::write(dir.join("SHA256SUMS.deb"), checksums)?;
    Ok(())
}
/// Build from the normalized archives together. This exercises sibling
/// dependencies even when the crates.io names are unavailable.
pub fn crates() -> Result<()> {
    crate::cargo(&[
        "package",
        "--workspace",
        "--exclude",
        "xtask",
        "--locked",
        "--no-verify",
    ])?;
    let root = tempfile::tempdir_in("target")?;
    let mut manifest =
        String::from("[workspace]\nresolver = \"3\"\nmembers = [\"ct-*/\"]\n\n[patch.crates-io]\n");
    for name in CRATES {
        let stem = format!("{name}-{VERSION}");
        let file = fs::File::open(format!("target/package/{stem}.crate"))?;
        tar::Archive::new(GzDecoder::new(file)).unpack(root.path())?;
        manifest.push_str(&format!("{name} = {{ path = \"{stem}\" }}\n"));
    }
    fs::write(root.path().join("Cargo.toml"), manifest)?;
    fs::copy("Cargo.lock", root.path().join("Cargo.lock"))?;
    crate::run(
        Command::new("cargo")
            .args(["build", "--workspace", "--manifest-path"])
            .arg(root.path().join("Cargo.toml")),
    )?;
    fs::create_dir_all(DIST)?;
    for name in CRATES {
        let file = format!("{name}-{VERSION}.crate");
        fs::copy(
            Path::new("target/package").join(&file),
            Path::new(DIST).join(file),
        )?;
    }
    Ok(())
}

fn sums(dir: &Path) -> Result<String> {
    let mut names = TARGETS.map(|(_, t)| archive(t)).to_vec();
    names.extend(CRATES.map(|name| format!("{name}-{VERSION}.crate")));
    names.extend(ARCHES.map(deb_name));
    names.extend([
        "ct.rb".into(),
        "ct.json".into(),
        format!("ct.{VERSION}.nupkg"),
    ]);
    names.sort();
    let mut out = String::new();
    for name in names {
        let bytes = fs::read(dir.join(&name)).with_context(|| format!("missing {name}"))?;
        out.push_str(&format!("{}  {name}\n", digest(&bytes)));
    }
    Ok(out)
}
fn manifest(dir: &Path, src: &str) -> Result<String> {
    let mut text = template(src)?;
    if text.contains("$sources") {
        text = text.replace("$sources", template("homebrew/release.rb.in")?.trim_end());
    }
    text = text.replace("$base", &base());
    for (key, target) in TARGETS {
        let placeholder = format!("${key}");
        if !text.contains(&placeholder) {
            continue;
        }
        let name = archive(target);
        let hash = digest(&fs::read(dir.join(&name))?);
        text = text
            .replace(&format!("{placeholder}_hash"), &hash)
            .replace(&placeholder, &name);
    }
    ensure!(!text.contains('$'), "unresolved placeholder in {src}");
    Ok(text)
}
pub fn manifests() -> Result<()> {
    let dir = Path::new(DIST);
    for (src, dest) in [
        ("homebrew/ct.rb.in", "ct.rb"),
        ("scoop/ct.json.in", "ct.json"),
    ] {
        fs::write(dir.join(dest), manifest(dir, src)?)?;
    }
    fs::write(dir.join("SHA256SUMS"), sums(dir)?)?;
    Ok(())
}

// The local formula must work with spaces, non-ASCII and special URL or
// manifest characters in a checkout path. Preserve path separators only.
fn file_url(path: &Path) -> Result<String> {
    use std::fmt::Write;
    ensure!(path.is_absolute(), "expected an absolute archive path");
    let mut url = String::from("file://");
    for b in path.to_str().context("archive path must be UTF-8")?.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            write!(url, "%{b:02X}")?;
        }
    }
    Ok(url)
}

/// Build a host-only tap. Keep its absolute URLs out of release artifacts.
pub fn homebrew_local() -> Result<()> {
    ensure!(
        cfg!(any(target_os = "macos", target_os = "linux")),
        "Homebrew requires macOS or Linux"
    );
    crate::cargo(&[
        "build",
        "--release",
        "--locked",
        "-p",
        "ct",
        "--target-dir",
        "target",
    ])?;
    let binary = fs::read("target/release/ct")?;
    let bytes = tarball(&[("ct", &binary, 0o755), ("LICENSE.md", LICENSE, 0o644)])?;
    let hash = digest(&bytes);
    let archives = Path::new("target/homebrew-archives");
    fs::create_dir_all(archives)?;
    let archive = archives
        .canonicalize()?
        .join(format!("ct-{VERSION}-{hash}.tar.gz"));
    fs::write(&archive, &bytes)?;
    let url = file_url(&archive)?;
    let sources = format!("  url \"{url}\"\n  sha256 \"{hash}\"");
    let formula = template("homebrew/ct.rb.in")?.replace("$sources", &sources);
    let tap = Path::new("target/homebrew-local");
    if !tap.join(".git").is_dir() {
        ensure!(
            !tap.exists(),
            "expected a new directory at {}",
            tap.display()
        );
        crate::run(Command::new("git").args(["init", "-b", "main"]).arg(tap))?;
    }
    commit_formula(tap, &formula, true)?;
    println!(
        "For an isolated Homebrew test with no existing ct-rust/tap:\nbrew tap ct-rust/tap \"$PWD/target/homebrew-local\"\nbrew install ct-rust/tap/ct\nbrew test ct-rust/tap/ct"
    );
    Ok(())
}

fn commit_formula(tap: &Path, formula: &str, local: bool) -> Result<()> {
    let git = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(tap);
        cmd
    };
    let status = git().args(["status", "--porcelain"]).output()?;
    ensure!(
        status.status.success() && status.stdout.is_empty(),
        "save changes in {} before rebuilding",
        tap.display()
    );
    fs::create_dir_all(tap.join("Formula"))?;
    let path = tap.join("Formula/ct.rb");
    ensure!(!tap.join("Formula").is_symlink() && !path.is_symlink());
    if fs::read_to_string(&path).ok().as_deref() != Some(formula) {
        fs::write(&path, formula)?;
        crate::run(git().args(["add", "Formula/ct.rb"]))?;
        let mut cmd = git();
        if local {
            cmd.args([
                "-c",
                "user.name=CT Rust local build",
                "-c",
                "user.email=ct@localhost",
                "-c",
                "commit.gpgsign=false",
            ]);
        }
        crate::run(cmd.args([
            "commit",
            "-m",
            &format!("Update CT Rust formula for {VERSION}"),
        ]))?;
    }
    Ok(())
}

fn unzip(bytes: &[u8], name: &str) -> Result<Vec<u8>> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    let mut out = vec![];
    zip.by_name(name)?.read_to_end(&mut out)?;
    Ok(out)
}
fn untar(bytes: &[u8], name: &str, mode: u32) -> Result<Vec<u8>> {
    let mut tar = tar::Archive::new(GzDecoder::new(bytes));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() == Path::new(name) {
            ensure!(
                entry.header().entry_type().is_file() && entry.header().mode()? == mode,
                "wrong mode for {name}"
            );
            let mut out = vec![];
            entry.read_to_end(&mut out)?;
            return Ok(out);
        }
    }
    anyhow::bail!("missing {name}")
}
pub fn check_deb(bytes: &[u8], arch: &str) -> Result<Vec<u8>> {
    let mut ar = ar::Archive::new(bytes);
    let mut read = |name: &str| -> Result<Vec<u8>> {
        let mut entry = ar.next_entry().context("missing deb member")??;
        ensure!(
            entry.header().identifier() == name.as_bytes(),
            "expected {name}"
        );
        let mut buf = vec![];
        entry.read_to_end(&mut buf)?;
        Ok(buf)
    };
    ensure!(read("debian-binary")? == b"2.0\n");
    let fields = untar(&read("control.tar.gz")?, "control", 0o644)?;
    ensure!(fields == control(arch)?.as_bytes());
    let data = read("data.tar.gz")?;
    let mut seen = std::collections::BTreeSet::new();
    for entry in tar::Archive::new(GzDecoder::new(&data[..])).entries()? {
        let entry = entry?;
        let path = entry.path()?.into_owned();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            ensure!(
                seen.contains(parent),
                "missing Debian directory {}",
                parent.display()
            );
        }
        if entry.header().entry_type().is_dir() {
            ensure!(entry.header().mode()? == 0o755);
            ensure!(seen.insert(path), "duplicate Debian directory");
        }
    }
    ensure!(untar(&data, "usr/share/doc/ct/copyright", 0o644)? == LICENSE);
    untar(&data, "usr/bin/ct", 0o755)
}
pub fn verify() -> Result<()> {
    let dir = Path::new(DIST);
    ensure!(
        fs::read_to_string(dir.join("SHA256SUMS"))? == sums(dir)?,
        "release checksum mismatch"
    );
    let rb = checked_formula(dir)?;
    for (key, target) in TARGETS {
        let name = archive(target);
        let bytes = fs::read(dir.join(&name))?;
        let url = format!("{}/{name}", base());
        let hash = digest(&bytes);
        if key == "windows" {
            let scoop: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("ct.json"))?)?;
            let win = &scoop["architecture"]["64bit"];
            ensure!(
                scoop["version"] == VERSION
                    && scoop["bin"] == "ct.exe"
                    && win["url"] == url
                    && win["hash"] == hash
            );
            let exe = unzip(&bytes, "ct.exe")?;
            ensure!(exe.starts_with(b"MZ"));
            let pkg = fs::read(dir.join(format!("ct.{VERSION}.nupkg")))?;
            check_chocolatey(&pkg, &exe)?;
        } else {
            ensure!(rb.contains(&format!("url \"{url}\"\n      sha256 \"{hash}\"")));
            let exe = untar(&bytes, "ct", 0o755)?;
            ensure!(untar(&bytes, "LICENSE.md", 0o644)? == LICENSE);
            if key.starts_with("linux") {
                let arch = if key == "linux_arm" { "arm64" } else { "amd64" };
                ensure!(check_deb(&fs::read(dir.join(deb_name(arch)))?, arch)? == exe);
            }
        }
    }
    println!(
        "Verified the seven crate checksums, five targets, Debian archives, NuGet, Scoop and Homebrew"
    );
    Ok(())
}

pub fn release_build(key: &str) -> Result<()> {
    let (_, target) = TARGETS
        .iter()
        .find(|(k, _)| *k == key)
        .context("unknown release target")?;
    crate::cargo(&[
        "build",
        "--locked",
        "--release",
        "-p",
        "ct",
        "--target",
        target,
    ])?;
    let path = std::env::current_dir()?.join(format!(
        "target/{target}/release/ct{}",
        std::env::consts::EXE_SUFFIX
    ));
    if key == "mac_arm" && cfg!(target_arch = "x86_64") {
        // The Intel runner cannot execute the Apple Silicon binary.
        ensure!(
            fs::read(&path)?.starts_with(&[0xcf, 0xfa, 0xed, 0xfe, 12, 0, 0, 1]),
            "expected arm64 Mach-O"
        );
    } else {
        smoke_test(&path)?;
    }
    build(key)
}

/// Probe a public catalog without installing anything on the caller's machine.
pub fn catalog(source: &str) -> Result<()> {
    const CHOCO: &[&str] = &[
        "choco",
        "search",
        "ct",
        "--exact",
        "--limit-output",
        "--no-color",
        "--source",
        "https://community.chocolatey.org/api/v2/",
    ];
    let args: &[&str] = match source {
        "chocolatey" => CHOCO,
        "winget" => &[
            "winget",
            "show",
            "--id",
            "ct-rust.ct",
            "--exact",
            "--version",
            VERSION,
            "--source",
            "winget",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
        _ => anyhow::bail!("expected chocolatey or winget"),
    };
    let mut command = Command::new(args[0]);
    command.args(&args[1..]);
    // Chocolatey can serve an explicit version before default search lists it.
    if source == "chocolatey" {
        let listed = query_catalog(source, &mut command)?;
        println!("listed={listed}");
        command.args(["--version", VERSION]);
    }
    let available = query_catalog(source, &mut command)?;
    println!("version={VERSION}");
    println!("available={available}");
    Ok(())
}

fn query_catalog(source: &str, command: &mut Command) -> Result<bool> {
    let result = command
        .output()
        .with_context(|| format!("querying {source}"))?;
    let code = result.status.code().context("catalog query interrupted")?;
    let stdout = String::from_utf8_lossy(&result.stdout);
    catalog_result(source, code as u32, stdout.trim()).with_context(|| {
        format!(
            "{source} query returned {code}: {stdout} {}",
            String::from_utf8_lossy(&result.stderr)
        )
    })
}

fn catalog_result(source: &str, code: u32, response: &str) -> Result<bool> {
    match (source, code) {
        ("chocolatey", 0) if response == format!("ct|{VERSION}") => Ok(true),
        ("chocolatey", 0) if response.is_empty() || response == "0 packages found." => Ok(false),
        ("winget", 0) => Ok(true),
        // WinGet NO_APPLICATIONS_FOUND and NO_MANIFEST_FOUND respectively.
        ("winget", 0x8A15_0014 | 0x8A15_0017) => Ok(false),
        _ => anyhow::bail!("could not determine catalog availability"),
    }
}

pub fn smoke_test(path: &Path) -> Result<()> {
    let work = tempfile::tempdir()?;
    let invoke = |args: &[&str]| -> Result<String> {
        let output = Command::new(path)
            .current_dir(work.path())
            .args(args)
            .output()?;
        ensure!(
            output.status.success(),
            "{path:?} {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8(output.stdout)?)
    };
    ensure!(invoke(&["--version"])?.trim() == format!("ct {VERSION}"));
    ensure!(invoke(&[])?.contains("Usage: ct "));
    let help = invoke(&["fake"])?;
    ensure!(help.contains("Usage: ct fake"));
    ensure!(fs::read_dir(work.path())?.next().is_none());
    invoke(&["fake", "--shape", "4,5,6"])?;
    let phantom = work.path().join("phantom.nii.gz");
    let original = fs::read(&phantom)?;
    ensure!(
        invoke(&["fake"])? == help,
        "existing file changed ct fake help"
    );
    ensure!(
        fs::read(&phantom)? == original,
        "ct fake changed an existing phantom"
    );
    let info = invoke(&["info", "phantom.nii.gz", "--json"])?;
    let volume: serde_json::Value = serde_json::from_str(&info)?;
    ensure!(
        volume["shape"] == serde_json::json!([4, 5, 6]) && volume["voxel_count"] == 120,
        "incorrect synthetic volume dimensions: {info}"
    );
    println!("{info}");
    Ok(())
}

pub fn publish() -> Result<()> {
    let tag = format!("ct-v{VERSION}");
    ensure!(
        std::env::var("GITHUB_REF_NAME")? == tag,
        "tag does not match the package version"
    );
    verify()?;
    let mut cmd = std::process::Command::new("gh");
    cmd.current_dir(DIST).args([
        "release",
        "create",
        &tag,
        "--verify-tag",
        "--generate-notes",
        "SHA256SUMS",
    ]);
    for line in sums(Path::new(DIST))?.lines() {
        cmd.arg(line.split_once("  ").context("missing checksum")?.1);
    }
    crate::run(&mut cmd)
}

/// Publish only a formula matching the actual public release binaries.
pub fn publish_tap() -> Result<()> {
    const PROJECT: &str = "ct-rust/ct-rust";
    const TAP: &str = "ct-rust/homebrew-tap";
    for repo in [PROJECT, TAP] {
        let result = Command::new("gh")
            .args([
                "repo",
                "view",
                repo,
                "--json",
                "visibility",
                "--jq",
                ".visibility",
            ])
            .output()?;
        ensure!(
            result.status.success() && result.stdout.trim_ascii() == b"PUBLIC",
            "expected an accessible public repository at {repo}"
        );
    }
    let tag = format!("ct-v{VERSION}");
    let release = Command::new("gh")
        .args([
            "release", "view", &tag, "--repo", PROJECT, "--json", "isDraft", "--jq", ".isDraft",
        ])
        .output()?;
    ensure!(
        release.status.success() && release.stdout.trim_ascii() == b"false",
        "publish {tag} before updating the tap"
    );
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    crate::run(
        Command::new("gh")
            .args(["release", "download", &tag, "--repo", PROJECT, "--dir"])
            .arg(dir)
            .args([
                "--pattern",
                "ct.rb",
                "--pattern",
                "*.tar.gz",
                "--pattern",
                "SHA256SUMS",
            ]),
    )?;
    let formula = checked_formula(dir)?;
    let tap = dir.join("homebrew-tap");
    crate::run(Command::new("gh").args(["repo", "clone", TAP]).arg(&tap))?;
    commit_formula(&tap, &formula, false)?;
    crate::run(
        Command::new("git")
            .current_dir(tap)
            .args(["push", "origin", "HEAD"]),
    )
}

fn checked_formula(dir: &Path) -> Result<String> {
    let expected = manifest(dir, "homebrew/ct.rb.in")?;
    ensure!(
        fs::read_to_string(dir.join("ct.rb"))? == expected,
        "released formula differs from the template or published binaries"
    );
    let sums = fs::read_to_string(dir.join("SHA256SUMS"))?;
    let files = TARGETS
        .iter()
        .filter(|(key, _)| *key != "windows")
        .map(|(_, target)| archive(target));
    for file in files.chain(["ct.rb".to_owned()]) {
        let hash = digest(&fs::read(dir.join(&file))?);
        let line = format!("{hash}  {file}");
        ensure!(
            sums.lines().any(|s| s == line),
            "release checksum mismatch for {file}"
        );
    }
    Ok(expected)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn local_archive_urls_are_literal() -> Result<()> {
        assert_eq!(
            file_url(Path::new("/tmp/ct #1/é?%.tar.gz"))?,
            "file:///tmp/ct%20%231/%C3%A9%3F%25.tar.gz"
        );
        Ok(())
    }

    #[test]
    fn public_tap_requires_matching_binaries_and_formula() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        for name in CRATES {
            fs::write(dir.join(format!("{name}-{VERSION}.crate")), name)?;
        }
        for (_, target) in TARGETS {
            fs::write(dir.join(archive(target)), target)?;
        }
        for arch in ARCHES {
            fs::write(dir.join(deb_name(arch)), arch)?;
        }
        fs::write(dir.join(format!("ct.{VERSION}.nupkg")), "example")?;
        fs::write(dir.join("ct.json"), "{}")?;
        let formula = manifest(dir, "homebrew/ct.rb.in")?;
        assert_eq!(
            formula
                .matches("url \"https://github.com/ct-rust/ct-rust/releases/")
                .count(),
            4
        );
        fs::write(dir.join("ct.rb"), &formula)?;
        fs::write(dir.join("SHA256SUMS"), sums(dir)?)?;
        assert_eq!(checked_formula(dir)?, formula);
        fs::write(dir.join("ct.rb"), "local build")?;
        assert!(checked_formula(dir).is_err());
        fs::write(dir.join("ct.rb"), formula)?;
        fs::write(dir.join(archive(TARGETS[0].1)), "different")?;
        assert!(checked_formula(dir).is_err());
        Ok(())
    }
    #[test]
    fn deb_roundtrip_and_wrong_architecture() -> Result<()> {
        let data = deb("arm64", b"sample")?;
        assert_eq!(check_deb(&data, "arm64")?, b"sample");
        assert!(check_deb(&data, "amd64").is_err());
        assert!(check_deb(&data[..128], "arm64").is_err());
        Ok(())
    }
    #[test]
    fn catalog_probes_distinguish_pending_versions_from_failed_queries() -> Result<()> {
        assert!(catalog_result("chocolatey", 0, &format!("ct|{VERSION}"))?);
        assert!(!catalog_result("chocolatey", 0, "")?);
        assert!(catalog_result("chocolatey", 0, "ct|99.99.99").is_err());
        assert!(catalog_result("chocolatey", 1, "").is_err());
        assert!(catalog_result("chocolatey", 0, "Unable to connect").is_err());
        assert!(catalog_result("winget", 0, "CT Rust")?);
        assert!(!catalog_result("winget", 0x8A15_0014, "")?);
        assert!(!catalog_result("winget", 0x8A15_0017, "")?);
        assert!(catalog_result("winget", 0x8A15_001A, "").is_err());
        Ok(())
    }
    #[test]
    fn windows_submissions_match_the_verified_x64_release() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let name = archive(WINDOWS);
        let mut exe = [0u8; 70];
        exe[..2].copy_from_slice(b"MZ");
        exe[60] = 64;
        exe[64..].copy_from_slice(b"PE\0\0\x64\x86");
        let zip = zip_bytes(&[("ct.exe", &exe)])?;
        let hash = digest(&zip);
        fs::write(dir.join(&name), &zip)?;
        fs::write(dir.join("SHA256SUMS"), format!("{hash}  {name}\n"))?;
        let out = dir.join("out");
        windows_packages(dir, &out)?;
        let pkg = fs::read(out.join(format!("chocolatey/ct.{VERSION}.nupkg")))?;
        assert_eq!(unzip(&pkg, "tools/ct.exe")?, exe);
        let manifests = out.join("winget/manifests/c/ct-rust/ct").join(VERSION);
        assert_eq!(fs::read_dir(&manifests)?.count(), 3);
        let installer = fs::read_to_string(manifests.join("ct-rust.ct.installer.yaml"))?;
        assert!(installer.contains(&format!("InstallerSha256: {}", hash.to_ascii_uppercase())));
        assert!(installer.contains(&format!("InstallerUrl: {}/{name}", base())));
        assert!(installer.contains("PortableCommandAlias: ct\n"));
        fs::write(dir.join("SHA256SUMS"), "")?;
        assert!(windows_packages(dir, &out).is_err());
        exe[68..].copy_from_slice(&[0x64, 0xaa]);
        let arm = zip_bytes(&[("ct.exe", &exe)])?;
        fs::write(dir.join(&name), &arm)?;
        fs::write(
            dir.join("SHA256SUMS"),
            format!("{}  {name}\n", digest(&arm)),
        )?;
        assert!(windows_packages(dir, &out).is_err());
        Ok(())
    }
    #[test]
    fn chocolatey_contains_executable_and_digest() -> Result<()> {
        let data = nupkg(b"MZtest")?;
        check_chocolatey(&data, b"MZtest")?;
        assert!(check_chocolatey(&data, b"MZdifferent").is_err());
        let verification = unzip(&data, "tools/VERIFICATION.txt")?;
        let wrong_metadata = zip_bytes(&[
            ("tools/ct.exe", b"MZtest"),
            ("tools/VERIFICATION.txt", &verification),
            ("ct.nuspec", b"<package/>"),
        ])?;
        assert!(check_chocolatey(&wrong_metadata, b"MZtest").is_err());
        Ok(())
    }
    #[test]
    fn chocolatey_uses_windows_zip_metadata_and_rejects_extra_entries() -> Result<()> {
        use zip::read::HasZipMetadata;
        let data = nupkg(b"MZtest")?;
        let mut zip = ZipArchive::new(Cursor::new(&data))?;
        for i in 0..zip.len() {
            assert_eq!(zip.by_index(i)?.get_metadata().system, zip::System::Dos);
        }
        let mut extra = ZipWriter::new_append(Cursor::new(data))?;
        extra.start_file("tools/extra.txt", SimpleFileOptions::default())?;
        let modified = extra.finish()?.into_inner();
        assert!(check_chocolatey(&modified, b"MZtest").is_err());
        Ok(())
    }
}
