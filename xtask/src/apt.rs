//! Flat repository for the two distribution packages. Private signing keys
//! stay in the operator's external GnuPG keyring.
use crate::{
    package::{ARCHES, DIST, check_deb, control, deb_name, digest},
    run,
};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, write::GzEncoder};
use std::{env, fs, io::Write, path::Path, process::Command};
use time::{OffsetDateTime, format_description::well_known::Rfc2822};

fn index(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut packages = String::new();
    for arch in ARCHES {
        let name = deb_name(arch);
        let bytes = fs::read(Path::new(DIST).join(&name))?;
        check_deb(&bytes, arch)?;
        fs::write(dir.join(&name), &bytes)?;
        packages.push_str(&control(arch)?);
        packages.push_str(&format!(
            "Filename: ./{name}\nSize: {}\nSHA256: {}\n\n",
            bytes.len(),
            digest(&bytes)
        ));
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(packages.as_bytes())?;
    let compressed = encoder.finish()?;
    let date = OffsetDateTime::now_utc()
        .format(&Rfc2822)?
        .replace("+0000", "UTC");
    let mut release = format!(
        "Origin: CT Rust\nLabel: CT Rust\nArchitectures: amd64 arm64\nDate: {date}\nSHA256:\n"
    );
    for (name, bytes) in [
        ("Packages", packages.as_bytes()),
        ("Packages.gz", &compressed),
    ] {
        fs::write(dir.join(name), bytes)?;
        release.push_str(&format!(" {} {:16} {name}\n", digest(bytes), bytes.len()));
    }
    fs::write(dir.join("Release"), release)?;
    Ok(())
}

fn sign(dir: &Path, id: &str) -> Result<()> {
    let gpg = || {
        let mut cmd = Command::new("gpg");
        cmd.current_dir(dir).args(["--batch", "--yes"]);
        cmd
    };
    for (action, name) in [
        ("--detach-sign", "Release.gpg"),
        ("--clearsign", "InRelease"),
    ] {
        run(gpg().args(["--local-user", id, "--armor", action, "-o", name, "Release"]))?;
    }
    let key = gpg().args(["--armor", "--export", id]).output()?;
    ensure!(
        key.status.success() && !key.stdout.is_empty(),
        "public key export failed"
    );
    fs::write(dir.join("ct.asc"), key.stdout)?;
    run(gpg().args(["--verify", "InRelease"]))?;
    run(gpg().args(["--verify", "Release.gpg", "Release"]))
}

pub fn publish_local() -> Result<()> {
    let id = env::var("GPG_KEY_ID").context("Set GPG_KEY_ID to the signing key fingerprint")?;
    ensure!(
        !id.trim().is_empty() && !id.starts_with('-'),
        "missing signing key fingerprint"
    );
    let dir = Path::new("target").join(env::var_os("APT_DIR").unwrap_or_else(|| "apt".into()));
    index(&dir)?;
    sign(&dir, &id)
}

#[cfg(feature = "apt-test")]
fn sign_fixture(dir: &Path) -> Result<()> {
    use pgp::{
        composed::{
            CleartextSignedMessage, DetachedSignature, KeyType, SecretKeyParamsBuilder,
            SignedPublicKey,
        },
        crypto::hash::HashAlgorithm,
        types::Password,
    };
    // Throwaway test identity. The private key never leaves this process.
    let mut rng = rand::rng();
    let secret = SecretKeyParamsBuilder::default()
        .key_type(KeyType::Ed25519Legacy)
        .can_sign(true)
        .can_certify(true)
        .primary_user_id("CT packaging test <test@example.invalid>".into())
        .build()?
        .generate(&mut rng)?;
    let release = fs::read_to_string(dir.join("Release"))?;
    let detached = DetachedSignature::sign_binary_data(
        &mut rng,
        &secret.primary_key,
        &Password::empty(),
        HashAlgorithm::Sha256,
        release.as_bytes(),
    )?;
    let inline =
        CleartextSignedMessage::sign(&mut rng, &release, &secret.primary_key, &Password::empty())?;
    let public = SignedPublicKey::from(secret);
    detached.verify(&public.primary_key, release.as_bytes())?;
    inline.verify(&public.primary_key)?;
    fs::write(
        dir.join("Release.gpg"),
        detached.to_armored_bytes(Default::default())?,
    )?;
    fs::write(
        dir.join("InRelease"),
        inline.to_armored_bytes(Default::default())?,
    )?;
    fs::write(
        dir.join("ct.asc"),
        public.to_armored_bytes(Default::default())?,
    )?;
    println!("Verified test repository signatures");
    Ok(())
}
#[cfg(all(test, feature = "apt-test"))]
#[test]
fn verify_ephemeral_signatures() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Release"), "Origin: CT Rust\n")?;
    sign_fixture(dir.path())
}
#[cfg(feature = "apt-test")]
pub fn test(install: bool) -> Result<()> {
    let dir = env::current_dir()?.join("target/apt-test");
    index(&dir)?;
    sign_fixture(&dir)?;
    if !install {
        return Ok(());
    }
    fs::write(
        dir.join("ct.list"),
        "deb [signed-by=/repo/ct.asc] file:/repo ./\n",
    )?;
    let engine = env::var("CONTAINER_ENGINE").unwrap_or_else(|_| "podman".into());
    let image = env::var("DEBIAN_IMAGE")
        .unwrap_or_else(|_| "docker.io/library/debian:bookworm-slim".into());
    let started = Command::new(&engine)
        .args([
            "run",
            "--detach",
            "--network=none",
            "--volume",
            &format!("{}:/repo:ro", dir.display()),
            &image,
            "sleep",
            "300",
        ])
        .output()?;
    ensure!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    let id = std::str::from_utf8(&started.stdout)?.trim();
    let exec = || {
        let mut cmd = Command::new(&engine);
        cmd.args(["exec", "--workdir", "/tmp", id]);
        cmd
    };
    let result = (|| {
        for args in [&["update"][..], &["install", "-y", "ct"]] {
            run(exec()
                .args([
                    "apt-get",
                    "-o",
                    "Dir::Etc::sourcelist=/repo/ct.list",
                    "-o",
                    "Dir::Etc::sourceparts=-",
                ])
                .args(args))?;
        }
        run(exec().args(["ct", "fake", "--shape", "4,5,6"]))?;
        let out = exec().args(["ct", "info", "phantom.nii.gz"]).output()?;
        ensure!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("4 × 5 × 6"),
            "installed ct failed"
        );
        Ok(())
    })();
    let cleanup = run(Command::new(engine).args(["rm", "-f", id]));
    result.and(cleanup)
}
