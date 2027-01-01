# Release packaging

The workspace version in Cargo.toml determines the tag, artifact names and
manifest URLs. Update the version and all sibling dependency constraints
together. Run `bin/ci` and `cargo package --workspace --locked` first.

## Cargo

An [existing package](https://docs.rs/ct/0.1.0/ct/) occupies `ct` version 0.1.0.
Confirm ownership of all names and select unused versions before a public release.
Publish in dependency order, waiting for the index between packages.
The wrapper includes a binary that delegates to the CLI library, so
`cargo install ct` installs a command named `ct`.

```sh
for crate in ct-core ct-dicom ct-fake ct-process ct-nifti ct-cli ct; do
  cargo publish --locked -p "$crate" || exit 1
done
```

## Binary releases

Dispatch the Packages workflow manually to obtain a test artifact. Pushing
a matching tag such as `ct-v0.1.0` builds the same packages and creates a
GitHub release. The workflow does not publish to other registries.

For local builds use Python 3.11+ and the corresponding Rust toolchain and
linker for each target. Run `cargo build --release --locked -p ct --target TARGET`
and then `bin/package KEY` on each builder. Linux packaging needs dpkg-deb.
Use musl-tools on native Linux or cargo-zigbuild for cross compilation.

| KEY | TARGET |
| --- | --- |
| mac_arm | aarch64-apple-darwin |
| mac_intel | x86_64-apple-darwin |
| linux_arm | aarch64-unknown-linux-musl |
| linux_intel | x86_64-unknown-linux-musl |
| windows | x86_64-pc-windows-gnu |

Run `choco pack target/chocolatey/ct.nuspec --output-directory target/dist`
on Windows. The package embeds ct.exe for automatic shimming. Alternatively,
`dotnet pack target/chocolatey/ct.nuspec --output target/dist` works with
.NET 11. Collect all outputs under a clean `target/dist/`, then run
`bin/package manifests`. This calculates actual SHA-256 digests and writes
the formula, Scoop manifest and SHA256SUMS. Never regenerate the archives
after producing the manifests for a release.

## Distribution after a release

- Homebrew maintainers copy `ct.rb` to `Formula/ct.rb` in
  `ct-rust/homebrew-tap` and run `brew test ct` after installation.
- Scoop maintainers copy `ct.json` to `bucket/ct.json` in
  `ct-rust/scoop-bucket`.
- Submit the tested `.nupkg` to a configured Chocolatey feed.
- Place the two released Debian packages in `target/dist`. With dpkg-dev,
  shasum and GnuPG installed, run `GPG_KEY_ID=FINGERPRINT bin/apt-repo`.
  This prepares a signed flat repository under `target/apt/` and exports
  the public key only. Host that directory over HTTPS and publish the
  fingerprint independently. For an isolated installation test use
  `bin/test-apt` with Podman. Its temporary signing identity and
  `target/apt-test/` output are for tests only.

See [INSTALL.md](../INSTALL.md) for end-user setup.
