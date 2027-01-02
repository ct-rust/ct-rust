# CT Rust

Read, write, and process 3D computed tomography images in Rust. Start with a
synthetic phantom and inspect the result in the [interactive documentation](https://ct-rust.github.io/).

Install from the [public Homebrew tap](https://github.com/ct-rust/homebrew-tap)
on macOS or Linux.

```sh
brew install ct-rust/tap/ct
```

See the [Windows installation notes](INSTALL.md#chocolatey) for the
Chocolatey v0.1.1 scan notice and current package availability.

To build from a checkout instead, run `cargo install --locked --path ct`
from the workspace root with Rust 1.99 or later.

Try the installed command in an empty directory.

```sh
ct
ct fake --seed 42 --shape 128,128,41 -o scan.nii.gz
ct info scan.nii.gz
ct window scan.nii.gz slice.png --slice 20 --center 40 --width 400
ct window scan.nii.gz slab.png --plane xz --slab 9 --projection max
ct convert scan.nii.gz scan.nii
ct normalize scan.nii scaled.nii
ct threshold scaled.nii mask.nii.gz --cutoff 0.5
ct measure scan.nii.gz mask.nii.gz --json
ct window scan.nii.gz overlay.png --mask mask.nii.gz
```

Use fresh filenames. Run `ct fake` to see generation options without
writing files, or `ct help <COMMAND>` for other examples. For scripts,
`ct series`, `ct segments`, `ct info`,
`ct locate`, `ct compare` and `ct measure` accept `--json`.
See [INSTALL.md](INSTALL.md) for Cargo, Homebrew, WinGet, Chocolatey, Scoop, and APT.

## Isolate a single insert

On the synthetic scan above, the range from 300 to 700 selects an insert
and the line pattern. Keep the region containing one zero-based voxel
inside the insert, then measure it on the original scan.

```sh
ct threshold scan.nii.gz band.nii.gz --cutoff 300 --upper 700
ct islands band.nii.gz insert.nii.gz --seed 90,37,20
ct measure scan.nii.gz insert.nii.gz --json
ct window scan.nii.gz insert.png --slice 20 --mask insert.nii.gz
```

The mask shrinks from 19,769 to 8,996 voxels. Only shared faces connect
voxels. `--largest` selects the same insert in this example. Use
`--min-size 100` to keep every region with at least 100 voxels.

## Locate and crop a region

```sh
ct locate insert.nii.gz --json
ct crop scan.nii.gz insert.nii.gz detail.nii.gz --margin 4
ct crop insert.nii.gz insert.nii.gz detail-mask.nii.gz --margin 4
ct measure detail.nii.gz detail-mask.nii.gz --json
ct window detail.nii.gz detail.png --mask detail-mask.nii.gz
```

The insert spans voxels (80, 28, 0) through (99, 47, 40), inclusive.
Four extra voxels on each face give a 28 × 28 × 41 crop because the
insert already reaches both ends of the z axis. The crop preserves the
original samples and shifts the spatial origin. Local indices change
while the physical centroid and measurements stay the same. Keep the
original full-size mask to restore any edits before DICOM SEG export.

## Restore and compare masks

Apply a stricter cutoff to the cropped scan and place the result back
on the full grid. Reuse the mask and margin from the original crop.

```sh
ct threshold detail.nii.gz edited.nii.gz --cutoff 450
ct uncrop-mask edited.nii.gz insert.nii.gz full.nii.gz --margin 4
ct compare insert.nii.gz full.nii.gz --difference changes.nii.gz --json
ct window scan.nii.gz changes.png --mask changes.nii.gz --slice 20
```

The synthetic example keeps 4,810 voxels and removes 4,186. `compare`
reports counts and Dice and Jaccard overlap scores. A `difference` of
zero means the masks agree at every voxel. The optional difference mask
selects voxels present in exactly one input. Verify the source of each
mask separately, especially when spatial transforms are missing.

## Check a DICOM SEG reader

[Download the synthetic CT and SEG example](https://github.com/ct-rust/ct-rust/raw/refs/heads/main/ct-cli/tests/fixtures/seg-45.zip)
and unzip it. Open the three images in `study/CT` and the matching `mask.dcm`.
The mask should contain 37 selected voxels, including all five in the last
row of the last slice. See the [reader check](spec/index.md#reader-compatibility)
for the expected counts and a comparison with the included NIfTI mask.

## Import a CT series

For a directory containing several DICOM series, start with
`ct series study/ --json`. The listing includes Series Numbers, CT type,
file counts and dimensions. It omits patient fields, filenames and UIDs.
Choose a unique number with `ct import study/ scan7.nii.gz --series-number 7`.
For repeated or missing numbers use `--series-from study/member.dcm` with
a known file from the desired series. Repeat the selection for `seg` and
`import-seg`. Keep outputs outside the source directory.

For nested folders of DICOM files, use `ct series study/ --recursive`.
Repeat `--recursive` on `import`, `seg` and `import-seg`. For indexed
media, pass the index itself, for example `ct series media/DICOMDIR`
and `ct import media/DICOMDIR scan7.nii.gz --series-number 7`. The
index reader opens referenced CT images and ignores unrelated files.

For one dedicated series, omit the selector throughout. Try the entire
workflow without patient data in a fresh working directory. The first
command creates a synthetic study with a DICOMDIR index and 41 CT slices.
Reuse the same study for both SEG commands. A new run with the same seed
repeats the pixel values and assigns new DICOM identifiers.

```sh
ct fake --dicom phantom --shape 128,128,41 --seed 42
ct series phantom/DICOMDIR
ct import phantom/DICOMDIR volume.nii.gz
ct threshold volume.nii.gz region.nii.gz --cutoff 300
ct measure volume.nii.gz region.nii.gz --json
ct seg phantom/DICOMDIR region.nii.gz region.dcm --algorithm "ct threshold"
ct segments region.dcm --json
ct import-seg phantom/DICOMDIR region.dcm restored.nii.gz
ct compare region.nii.gz restored.nii.gz --json
ct window volume.nii.gz check.png --mask restored.nii.gz
ct resample volume.nii.gz aligned.nii.gz --spacing 1
ct resample region.nii.gz labels.nii.gz --spacing 1 --labels
```

Supply a file or a directory containing one classic or Enhanced CT series.
The [DICOM importer](ct-dicom/README.md) accepts native little-endian,
RLE Lossless and JPEG Lossless Process 14. Version 0.2.0 adds JPEG-LS
Lossless (.80) and JPEG 2000 Lossless (.90). All three JPEG families
support frames split across fragments. The importer orders slices by position,
rescales each frame to HU and records the scanner transform, including tilt.

The example cutoff is illustrative. Verify that the mask belongs to the
source series before exporting SEG. SEG requires the original grid and
retains identifying UIDs. Keep it private. `import-seg` checks source
references and geometry before placing a single binary segment on that
grid. Omitted planes become zero. To work on patient-aligned axes,
resample to isotropic RAS+ in millimetres. Use `--labels` for discrete masks.

To keep overlapping masks separate, export them together with `--add-mask`.
The first mask is segment 1. The following example adds a narrower range
as segment 2 and checks its round trip.

```sh
ct threshold volume.nii.gz range.nii.gz --cutoff 300 --upper 700
ct seg phantom/DICOMDIR region.nii.gz both.dcm --add-mask range.nii.gz --algorithm "ct threshold"
ct segments both.dcm --json
ct import-seg phantom/DICOMDIR both.dcm selected.nii.gz --segment-number 2
ct compare range.nii.gz selected.nii.gz --json
```

`window` renders a single slice or a maximum, minimum or mean projection.
XY, XZ and YZ are storage planes. With `--mask`, orange highlights indicate
a selected voxel anywhere in the slab. Use `measure` on the original volume and
a binary mask to report the selected intensities and physical volume.

## Libraries

| Crate | Wrapper feature | Purpose |
| --- | --- | --- |
| [ct](ct/) | defaults | Library entry point and the installable `ct` command |
| [ct-core](ct-core/) | always available | Volume, geometry and checked indexing |
| [ct-dicom](ct-dicom/) | `dicom` | Import classic or Enhanced CT, read and write binary SEG, generate a DICOM study with `fake` |
| [ct-nifti](ct-nifti/) | `nifti` | Read and write .nii and .nii.gz |
| [ct-process](ct-process/) | `process` | Resampling, projections, windowing, statistics, connected regions, cropping and mask comparison |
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
extensions, is discarded. DICOM output covers binary SEG and synthetic
classic CT file sets generated from the built-in phantom.
4D series and raw scanner data are outside the current scope. See the [format and processing specification](spec/index.md).

The CLI runs locally. Images, filenames, and metadata may identify individuals.
Use synthetic data in examples, tests, bug reports, and screenshots. These
tools do not anonymize images and have no clinical validation.

See [tasks.md](tasks.md) for the software comparison and prioritized roadmap.

## Development

- `cargo xtask ci` checks formatting, Clippy, unit, integration and documentation tests, individual features and the viewer phantom.
- `cargo test --locked -p ct-cli --test interop` checks DICOM and NIfTI fixtures, SEG references and pixel packing, measurements and resampling in Rust.
- `cargo doc --workspace --no-deps` builds the API reference.
- `cargo xtask site` checks and builds the [SvelteKit and Lily documentation](ct-rust.github.io/).
- [Packaging](packaging/README.md) describes builds, release artifacts and signing.

The NIfTI model, file handling, packaging, and site setup adapt code from
[MRI Rust](https://github.com/mri-rust/mri-rust). The workspace layout and Pages
export follow [HL7 Rust](https://github.com/hl7-rust/hl7-rust).

Licensed under the [MIT License](LICENSE.md).
