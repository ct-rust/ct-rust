# Release packaging

The workspace version in Cargo.toml determines the tag, artifact names and
manifest URLs. Update the version and all sibling dependency constraints
together. Run `cargo xtask ci` and `cargo xtask package crates` first.
The private `xtask` crate is excluded from publication. The second command
builds a temporary workspace from all seven normalized `.crate` archives
with local patches for sibling dependencies and checks that it compiles.
This avoids depending on the crates.io name owners for verification.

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
`target/dist/`, run `cargo xtask package crates`, `cargo xtask package manifests`, then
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
the CLI version and checks that bare `ct` and `ct fake` only show help.
It generates a 4 × 5 × 6 scan, runs `ct fake` again, compares the saved
bytes and checks the dimensions and voxel count via `ct info --json`.
An independent Linux runner regenerates the Chocolatey package and all
three manifests from the release ZIP. The files must match the Windows
artifact byte for byte before publishing.

To reproduce the candidate files locally, put the Windows ZIP and
`SHA256SUMS` for the workspace version in `target/dist/`, then run
`cargo xtask windows-packages`. The task checks the ZIP digest and the
executable's x64 PE header before writing to `target/windows/`. It leaves
the original download intact. Compare the logged SHA-256 with the tested
`windows-community` artifact for this version.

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
`ct.exe`. The SHA-256 of the [Chocolatey submission](https://github.com/ct-rust/ct-rust/actions/runs/53304009256/job/165076659011)
is `f3a0619d10f3f892c8b3664bd88c0cf50ed61cca591f212aa200917ce9474a6b`.

### Review a Chocolatey scan

Run `cargo xtask review-chocolatey 0.1.1` or dispatch
[Review published Chocolatey files](https://github.com/ct-rust/ct-rust/actions/workflows/chocolatey-review.yml).
The task reads the public page and feed, checks the submitted archive's
SHA-256 and compares the embedded executable with the released Windows ZIP.
It never runs the downloaded executable. A matching hash establishes file
identity. It cannot establish whether the executable is safe.

Chocolatey [classified the v0.1.1 warning as a note](https://github.com/ct-rust/ct-rust/actions/runs/53310751072/job/165097166965)
that permits approval. The [v0.1.1 feed check](https://github.com/ct-rust/ct-rust/actions/runs/53310382411/job/165095981234)
reproduced the archive hash above. Both the package and ZIP contain
`ct.exe` with SHA-256 `c0406963493fc10566f229cbb846934bcf131f76ba4a804ad1003e48c0e59658`.
Check the [package report](https://www.virustotal.com/gui/file/f3a0619d10f3f892c8b3664bd88c0cf50ed61cca591f212aa200917ce9474a6b/detection)
and [executable report](https://www.virustotal.com/gui/file/c0406963493fc10566f229cbb846934bcf131f76ba4a804ad1003e48c0e59658/detection)
separately. Record each detecting vendor, label, scan date and affected hash.
Follow [Chocolatey moderation guidance](https://docs.chocolatey.org/en-us/community-repository/moderation/).
If review supports a false positive, [request review by the detecting vendor](https://docs.virustotal.com/docs/false-positive).

### Verify the public listings

Run [Windows public catalogs](https://github.com/ct-rust/ct-rust/actions/workflows/windows-catalogs.yml)
on the branch for the release. Each package manager uses a fresh runner.
Read the run summary for each source. An absent version skips installation.
A query error fails the job. When the version is available, the workflow
installs it from the public source, tests the command and verifies removal.
For Chocolatey it first tries `choco install ct`. If the default search
has no listing and installation fails, it tests the explicit version and
records the fallback in the summary.
Confirm both installations before announcing availability.

For a read-only lookup on Windows, use `cargo xtask catalog winget` or
`cargo xtask catalog chocolatey`. Each prints the workspace version and
`available=true` or `available=false`. Chocolatey also prints `listed` for
the default search without a version.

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
