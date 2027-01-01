# CT Rust

Read, write, and process 3D computed tomography images in Rust. Start with a
synthetic phantom and inspect the result in the [interactive documentation](ct-rust.github.io/).

```sh
cargo install --locked --path ct
ct fake --help
ct fake --seed 42 --shape 128,128,41 -o scan.nii.gz
ct info scan.nii.gz
ct window scan.nii.gz slice.png --slice 20 --center 40 --width 400
ct window scan.nii.gz slab.png --plane xz --slab 9 --projection max
ct convert scan.nii.gz scan.nii
ct normalize scan.nii scaled.nii
ct threshold scaled.nii mask.nii.gz --cutoff 0.5
ct measure scan.nii.gz mask.nii.gz --json
```

Run from the workspace root with Rust 1.99 or later. Use fresh filenames.
See [INSTALL.md](INSTALL.md) for Cargo, Homebrew, Chocolatey, Scoop, and APT.

## Import a CT series

```sh
ct import series/ volume.nii.gz
ct threshold volume.nii.gz region.nii.gz --cutoff 300
ct measure volume.nii.gz region.nii.gz --json
ct seg series/ region.nii.gz region.dcm --algorithm "ct threshold"
ct resample volume.nii.gz aligned.nii.gz --spacing 1
ct resample region.nii.gz labels.nii.gz --spacing 1 --labels
```

Supply a file or a directory containing one classic or Enhanced CT series.
The [DICOM importer](ct-dicom/README.md) accepts native little-endian,
RLE Lossless and selected JPEG Lossless inputs. It orders slices by position,
rescales each frame to HU and records the scanner transform, including tilt.

The example cutoff is illustrative. Verify that the mask belongs to the
source series before exporting SEG. SEG requires the original grid and
retains identifying UIDs. Keep it private. To work on patient-aligned axes,
resample to isotropic RAS+ in millimetres. Use `--labels` for discrete masks.

`window` renders a single slice or a maximum, minimum or mean projection.
XY, XZ and YZ are storage planes. Use `measure` on the original volume and
a binary mask to report the selected intensities and physical volume.

## Libraries

| Crate | Wrapper feature | Purpose |
| --- | --- | --- |
| [ct](ct/) | defaults | Library entry point and the installable `ct` command |
| [ct-core](ct-core/) | always available | Volume, geometry and checked indexing |
| [ct-dicom](ct-dicom/) | `dicom` | Import classic or Enhanced CT and export binary SEG |
| [ct-nifti](ct-nifti/) | `nifti` | Read and write .nii and .nii.gz |
| [ct-process](ct-process/) | `process` | Resampling, projections, windowing, statistics and masking |
| [ct-fake](ct-fake/) | `fake` | Geometric phantom with seeded noise |
| [ct-cli](ct-cli/) | `cli` | Argument parsing and command implementations |

The wrapper enables all five features by default, including the executable.
Library users can disable defaults to avoid building the CLI. For example,
in a sibling project set the path to the wrapper directory.

```toml
[dependencies]
ct = { path = "../ct", default-features = false, features = ["fake", "nifti", "process"] }
```

```rust
fn main() -> ct::nifti::Result<()> {
    let mut image = ct::fake::phantom([128, 128, 41], 42)?;
    ct::process::normalize(&mut image)?;
    ct::process::threshold(&mut image, 0.5)?;
    ct::nifti::write("mask.nii.gz", &image)
}
```

## Scope and data handling

This release supports single-file scalar NIfTI-1 volumes. Output is float32
with spatial calibration preserved. Other metadata, including free text and
extensions, is discarded. DICOM writing is limited to binary SEG.
4D series and raw scanner data are outside the current scope. See the [format and processing specification](spec/index.md).

The CLI runs locally. Images, filenames, and metadata may identify individuals.
Use synthetic data in examples, tests, bug reports, and screenshots. These
tools do not anonymize images and have no clinical validation.

See [tasks.md](tasks.md) for the software comparison and prioritized roadmap.

## Development

- `bin/ci` runs formatting, Clippy, unit, integration, and documentation tests and checks each feature separately.
- `uv run --with nibabel python bin/test-nibabel` checks scaling and orientation with an independent reader.
- `uv run --with nibabel --with scipy --with pydicom --with SimpleITK python bin/test-dicom --gdcm --pydicom` checks decoding, masks and resampling. Add `--dcm2niix` with dcm2niix installed.
- `cargo doc --workspace --no-deps` builds the API reference.
- `make site` checks and builds the [SvelteKit and Lily documentation](ct-rust.github.io/).
- [Packaging](packaging/README.md) describes builds, release artifacts and signing.

The NIfTI model, file handling, packaging, and site setup adapt code from
[MRI Rust](https://github.com/mri-rust/mri-rust). The workspace layout and Pages
export follow [HL7 Rust](https://github.com/hl7-rust/hl7-rust).

Licensed under the [MIT License](LICENSE.md).
