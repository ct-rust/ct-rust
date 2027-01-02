# Release packaging

The workspace version in Cargo.toml determines the tag, artifact names and
manifest URLs. Update the version and all sibling dependency constraints
together. Run `cargo xtask ci` and `cargo package --workspace --exclude xtask --locked` first.
The private `xtask` crate is excluded from publication.

## Cargo

An [existing package](https://docs.rs/ct/0.1.0/ct/) occupies `ct` version 0.1.0.
Confirm ownership of all names and select unused versions before a public release.
Publish in dependency order, waiting for the index between packages.
The wrapper includes a binary that delegates to the CLI library, so
`cargo install ct` installs a command named `ct`.

```sh
for crate in ct-core ct-fake ct-dicom ct-process ct-nifti ct-cli ct; do
  cargo publish --locked -p "$crate" || exit 1
done
```

## Binary releases

Dispatch the Packages workflow manually to obtain a test artifact. Pushing
a matching tag such as `ct-v0.1.0` builds the same packages and creates a
GitHub release. The workflow does not publish to other registries.

Use `cargo xtask release-build KEY` on each builder with the corresponding
Rust target and linker installed. This builds the executable, smoke tests it
when runnable and creates the archives. For cross compilation, build with
`cargo build --release --locked -p ct --target TARGET` followed by
`cargo xtask package KEY`. Linux builders use musl-tools for linking.

| KEY | TARGET |
| --- | --- |
| mac_arm | aarch64-apple-darwin |
| mac_intel | x86_64-apple-darwin |
| linux_arm | aarch64-unknown-linux-musl |
| linux_intel | x86_64-unknown-linux-musl |
| windows | x86_64-pc-windows-gnu |

Rust creates both Debian archives and a Chocolatey package embedding
`tools/ct.exe` for automatic shimming. Collect all outputs under a clean
`target/dist/`, run `cargo xtask package manifests`, then
`cargo xtask test-packages`. These steps generate and check SHA256SUMS,
the formula and the Scoop manifest, and compare the packaged binaries.
Regenerate the manifests whenever an archive changes.

## Homebrew

The [Homebrew install command](../INSTALL.md#homebrew) is
`brew install ct-rust/tap/ct`.

The macOS Packages job tests the same formula name against a local
archive. To reproduce this test, use a disposable Homebrew installation
with no existing `ct-rust/tap`. The second command registers the checkout
as the tap's source for that installation.

```sh
cargo xtask homebrew-local
brew tap ct-rust/tap "$PWD/target/homebrew-local"
brew install ct-rust/tap/ct
brew test ct-rust/tap/ct
```

Keep `target/homebrew-local` and `target/homebrew-archives` in place
for the test. To return to the public source, uninstall the test formula
and run `brew untap ct-rust/tap` before installing the public release.

The [public tap](https://github.com/ct-rust/homebrew-tap) has its own
[install workflow](https://github.com/ct-rust/homebrew-tap/actions/workflows/install.yml).
It installs the fully qualified formula on clean Apple Silicon and Intel
Macs. Publishing the main release alone leaves the separate tap unchanged.

After the tagged release is public, run these commands from the matching
checkout with GitHub CLI and Git write access to the tap.

```sh
cargo xtask publish-tap
brew install ct-rust/tap/ct
brew test ct-rust/tap/ct
```

The Rust task checks repository visibility and release status, downloads
the released macOS and Linux archives, formula and checksums, regenerates
the formula, and checks for exact agreement. It then commits only
`Formula/ct.rb` in a temporary clone and pushes to the default branch.

## Windows community packages

Run [Windows community packages](https://github.com/ct-rust/ct-rust/actions/workflows/windows-packages.yml)
on `main` with the published tag, for example `ct-v0.1.1`. Leave
`publish_chocolatey` off to validate both packages without publishing.
The workflow installs and removes each package on Windows x64. It verifies
the CLI version, checks that bare `ct` and `ct fake` only show help,
and generates and inspects a small scan. Download the `windows-community`
artifact from a successful run for submission.

To reproduce the candidate files locally, put the Windows ZIP and
`SHA256SUMS` for the workspace version in `target/dist/`, then run
`cargo xtask windows-packages`. The task checks the ZIP digest and the
executable's x64 PE header before writing to `target/windows/`. It leaves
the original download intact.

- For [WinGet](https://learn.microsoft.com/en-us/windows/package-manager/package/repository),
  submit only the three YAML files under
  `winget/manifests/c/ct-rust/ct/VERSION/` to the corresponding
  `manifests/c/ct-rust/ct/VERSION/` directory in `microsoft/winget-pkgs`.
  The installer references the published ZIP and its SHA-256.
- For [Chocolatey](https://docs.chocolatey.org/en-us/create/commands/push/),
  enable `publish_chocolatey` for a publishing run with the Actions secret
  `CHOCOLATEY_API_KEY` configured. Only the final upload step uses the key.
  The job submits the tested `chocolatey/ct.VERSION.nupkg` to
  `https://push.chocolatey.org/` after both installation tests pass.

The v0.1.1 community package updates the project links and verification
instructions. The [GitHub release](https://github.com/ct-rust/ct-rust/releases/tag/ct-v0.1.1)
keeps its original `.nupkg` and checksums. Both packages contain the same
`ct.exe`. Confirm each catalog lists the release before announcing availability.

## Distribution after a release

The **Verify Debian packages from published binaries** workflow takes a
release tag matching the workspace version. It checks the Linux archives
against `SHA256SUMS`, runs `cargo xtask package debs` to wrap the original
executables and tests installation through a signed repository on amd64
and arm64. Compare the two runs' checksums before publishing the Debian
artifacts. CT v0.1.0 distributes those checksums as `SHA256SUMS.deb`.

- Scoop maintainers copy `ct.json` to `bucket/ct.json` in
  `ct-rust/scoop-bucket`.
- Place the two released Debian packages in `target/dist`. With the signing
  key in GnuPG, run `GPG_KEY_ID=FINGERPRINT cargo xtask apt-repo`.
  This prepares a signed flat repository under `target/apt/` and exports
  the public key only. Host that directory over HTTPS and publish the
  fingerprint independently. For an isolated installation test use
  `cargo test-apt` with Podman or set `CONTAINER_ENGINE=docker`.
  `cargo test-apt --sign-only` builds and verifies the test repository
  without a container. The optional Rust OpenPGP dependency generates an
  in-memory test key. Never distribute the test repository in `target/apt-test/`.

See [INSTALL.md](../INSTALL.md) for end-user setup.
