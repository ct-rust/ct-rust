# Install CT Rust

The [existing ct crate](https://docs.rs/ct/0.1.0/ct/) is a different project.
Use the checkout command until CT Rust has a confirmed registry release.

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

Once the public tap and matching release are available, install on macOS
or Linux with one command.

```sh
brew install ct-rust/tap/ct
```

Homebrew resolves `ct-rust/tap` to [ct-rust/homebrew-tap](https://github.com/ct-rust/homebrew-tap).
If cloning stops at `could not read Username`, check whether the repository
is publicly accessible. A public tap should require no GitHub credentials.
Until publication, use the [checkout instructions](#from-the-checkout).

## Package channels

This checkout contains the packaging definitions. The following commands
require the respective registry release or repository setup. No public
package availability is assumed.

| Channel | One-time setup or prerequisite | Install |
| --- | --- | --- |
| Cargo | Obtain the registry names and release the seven crates under unused versions | `cargo install ct` |
| Homebrew | Requires the public tap and matching GitHub release | `brew install ct-rust/tap/ct` |
| Chocolatey | Use a feed containing the approved package, or add the local feed below | `choco install ct` |
| Scoop | After the bucket is published, run `scoop bucket add ct-rust https://github.com/ct-rust/scoop-bucket` | `scoop install ct` |
| Debian and Ubuntu | Add a signed source as described below | `sudo apt install ct` |

The project's binaries target Intel and Apple Silicon Macs, amd64 and arm64 Linux,
and x64 Windows. See [packaging](packaging/README.md) to build these files.

### Local Windows package

In an elevated PowerShell session, use the local directory containing the
generated `.nupkg` as a Chocolatey feed.

```powershell
choco source add --name=ct-local --source="$((Resolve-Path target/dist).Path)"
choco install ct --source=ct-local
```

### Debian and Ubuntu

For a single downloaded package, verify its checksum and use
`sudo apt install ./ct_0.1.0_amd64.deb` or the arm64 equivalent.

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
