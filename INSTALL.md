# Install CT Rust

The [existing ct crate](https://docs.rs/ct/0.1.0/ct/) is a different project.
Use Homebrew, [Chocolatey](#chocolatey) or the checkout command for CT Rust.

## From the checkout

Use Rust 1.99 or newer. Run in the directory containing the workspace Cargo.toml.

```sh
cargo install --locked --path ct
ct --version
ct fake --help
```

To run without installing, use `cargo run -p ct -- fake --help`.
The standalone CLI crate can also be installed with
`cargo install --locked --path ct-cli`, which supplies the `ct-cli` executable.

## Homebrew

Install on macOS or Linux. Homebrew automatically adds the
[public tap](https://github.com/ct-rust/homebrew-tap) and downloads the
matching [release](https://github.com/ct-rust/ct-rust/releases/latest)
for Apple Silicon, Intel x86-64 or Linux arm64.

```sh
brew install ct-rust/tap/ct
ct --version
brew test ct-rust/tap/ct
```

If an earlier attempt failed while cloning the missing repository,
retry `brew install ct-rust/tap/ct`. No GitHub login is required.
If Homebrew reported that it cloned an empty repository, run
`brew untap ct-rust/tap` first to remove that cached empty checkout.
To update an installed copy, run `brew update` followed by
`brew upgrade ct-rust/tap/ct`.

Starting with v0.1.1, `ct fake` prints help and leaves any existing
`phantom.nii.gz` untouched. Use `ct fake -o sample.nii.gz` to write a new file.

## Chocolatey

On Windows x64, use an elevated PowerShell session. The community feed
[serves v0.1.1 by version](https://github.com/ct-rust/ct-rust/actions/runs/53304705957/job/165078190825)
while the default listing is under review.

```powershell
choco install ct --version=0.1.1 --source https://community.chocolatey.org/api/v2/
ct --version
ct fake
```

If you use an offline feed, see [Local Windows package](#local-windows-package).

## Package channels

Check each channel's prerequisites before installing.

| Channel | One-time setup or prerequisite | Install |
| --- | --- | --- |
| Cargo | Obtain the registry names and release the seven crates under unused versions | `cargo install ct` |
| Homebrew | [Public CT tap](https://github.com/ct-rust/homebrew-tap) | `brew install ct-rust/tap/ct` |
| WinGet | Windows x64, after [the submission](https://github.com/microsoft/winget-pkgs/pull/525948) reaches the community catalog | `winget install --id ct-rust.ct --exact` |
| Chocolatey | Windows x64, use the [versioned command](#chocolatey) until default listing approval | `choco install ct` |
| Scoop | After the bucket is published, run `scoop bucket add ct-rust https://github.com/ct-rust/scoop-bucket` | `scoop install ct` |
| Debian and Ubuntu | Add a signed source as described below | `sudo apt install ct` |

The project's binaries target Intel and Apple Silicon Macs, amd64 and arm64 Linux,
and x64 Windows. See [packaging](packaging/README.md) to build these files.

On Windows, check for the required version in the public source before
installing. If the listing is pending, use the [local package](#local-windows-package).

```powershell
winget show --id ct-rust.ct --exact --source winget --version 0.1.1
choco search ct --exact --version=0.1.1 --source https://community.chocolatey.org/api/v2/
```

### Local Windows package

For Windows x64, download [ct.0.1.1.nupkg](https://github.com/ct-rust/ct-rust/releases/download/ct-v0.1.1/ct.0.1.1.nupkg)
and [SHA256SUMS](https://github.com/ct-rust/ct-rust/releases/download/ct-v0.1.1/SHA256SUMS)
to an empty folder. In an elevated PowerShell session in that folder,
compare the hash with the `ct.0.1.1.nupkg` entry before installing.

```powershell
Get-FileHash .\ct.0.1.1.nupkg -Algorithm SHA256
Select-String -SimpleMatch 'ct.0.1.1.nupkg' .\SHA256SUMS
```

If the hashes match, use that folder as a one-time Chocolatey source.

```powershell
choco install ct --version=0.1.1 --source "$PWD"
ct --version
ct fake
```

### Debian and Ubuntu

For a single downloaded package, verify its checksum against the release's
`SHA256SUMS` (v0.1.0 used a separate `SHA256SUMS.deb`) and use
`sudo apt install ./ct_0.1.1_amd64.deb` or the arm64 equivalent.

For updates through APT, first obtain the repository URL and signing key
fingerprint from the maintainer through a trusted channel. Set `CT_APT_URL`
to the repository URL without a trailing slash. Verify the displayed
fingerprint before installing the key.

```sh
curl -fsSLo ct.asc "$CT_APT_URL/ct.asc"
gpg --show-keys --fingerprint ct.asc
```

Once verified, scope the key to this repository.

```sh
sudo install -Dm644 ct.asc /etc/apt/keyrings/ct.asc
echo "deb [signed-by=/etc/apt/keyrings/ct.asc] $CT_APT_URL ./" |
  sudo tee /etc/apt/sources.list.d/ct.list
sudo apt update
sudo apt install ct
```
