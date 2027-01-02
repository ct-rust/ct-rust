# ct-dicom

Read a regular classic or Enhanced CT series into a `ct_core::Volume`.
Read or write binary masks as a DICOM Segmentation Storage object. This is
research software with no clinical validation.

```rust
let volume = ct_dicom::read("series")?;
println!("{:?}", volume.shape());
```

## Generate a test study

Enable the `fake` feature to write the built-in phantom to a new directory.

```rust
ct_dicom::write_phantom("phantom", [128, 128, 41], 42)?;
let volume = ct_dicom::read("phantom/DICOMDIR")?;
assert_eq!(volume.shape(), [128, 128, 41]);
```

The equivalent command is `ct fake --dicom phantom --shape 128,128,41 --seed 42`.
`phantom/CT` contains signed 16-bit classic CT slices with 1 mm spacing.
The index supports up to 32,764 slices. The seed reproduces the pixels,
while timestamps and UIDs are assigned at export. Keep the same study to
read back a SEG. The CT instances and their derived SEG carry Synthetic
Data (0008,001C) set to `YES`.

## Discover and select a series

```sh
ct series study/
ct series study/ --json
ct import study/ scan.nii.gz --series-number 7
```

Use a unique Series Number from the listing. If a number is repeated
or missing, replace `--series-number 7` with `--series-from study/member.dcm`
using a known CT instance from the series. In a mixed directory use the
same selector for `import`, `seg` and `import-seg`.

```rust
let summaries = ct_dicom::list_series("study")?;
let selection = ct_dicom::SeriesSelector::Number(7);
let volume = selection.read("study")?;
let mask = selection.read_seg("study", "region.dcm")?;
```

`SeriesSelector::FromFile(path)` matches the member's study, series
and SOP instance UIDs against the source. Use `selection.write_seg` to
export a mask against that series. The free functions use
`SeriesSelector::Strict`, requiring one dedicated CT series.

By default, discovery and explicit selection inspect regular files directly
in the source directory. They group CT images by Series Instance UID and skip
other parseable SOP classes. Use a directory of supported Part 10 files.
An unreadable file, unsupported transfer syntax, duplicate CT instance
or conflicting series metadata fails the scan. The limit is 65,536 CT
files. The listing returns no paths, UIDs or patient fields.

`shape` gives columns, rows and total declared frames. One Enhanced CT
file can contain many frames. `unique_number` only describes the selector.
The listing does not decode pixels or confirm that a stack can be imported.

## Nested directories and DICOMDIR

```rust
let summaries = ct_dicom::list_series_recursive("study")?;
let reader = ct_dicom::SeriesSelector::Number(7).reader(true);
let volume = reader.read("study")?;
let mask = reader.read_seg("study", "region.dcm")?;
```

The CLI equivalent is `--recursive` or `-r` on each command. Scans skip
links inside the tree and stop with an error beyond 32 directory levels
or 131,072 entries. All regular files must be parseable DICOM files.

For a file set with an index, pass the `DICOMDIR` file directly to
`list_series`, `read`, `read_seg` or `write_seg`, or use the corresponding
methods on a selector. For example, `ct series media/DICOMDIR --json`
lists referenced CT series. A directory walk encountering an index fails
so that unlisted images cannot accidentally join the indexed series.

The index reader supports Explicit VR Little Endian directory records
with a patient, study, series and image hierarchy. It checks record links,
File IDs, referenced CT class, instance, transfer syntax, study and series.
It opens only referenced classic and Enhanced CT files. File IDs must use
one to eight components of one to eight uppercase letters, digits or
underscores. The reader rejects links in CT paths. It does not repair
obsolete or inconsistent indices, infer extensions or search for renamed files.

## Import

Use `ct import series/ scan.nii.gz` for a dedicated directory or
`ct import scan.dcm scan.nii.gz` for one file. Without a selector, every
regular file directly in the directory must belong to the series.
Keep outputs outside it.

| Input | Supported subset |
| --- | --- |
| Object | DICOM Part 10, classic CT Image Storage or Enhanced CT Image Storage, matching file and dataset SOP UIDs |
| Native pixels | Implicit or Explicit VR Little Endian, OW pixel data |
| Compressed pixels | RLE Lossless (one fragment per frame), JPEG Lossless Process 14 (.57 or .70), JPEG-LS Lossless (.80) or JPEG 2000 Lossless (.90) |
| Samples | Single-energy, biped MONOCHROME2, 16 bits allocated, 12–16 stored, signed or unsigned |
| Geometry | One study, series and frame of reference, unique instances and frames, uniform orientation and pixel spacing, regular positions including linear gantry tilt |
| Calibration | Slope and intercept for every frame. Enhanced CT requires HU. Classic CT may imply HU under the [CT Image Module](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.2.html). |

Enhanced CT uses shared and per-frame functional groups for orientation,
position, pixel measures and intensity transforms. The reader orders frames
by position along the slice normal and preserves their complete displacement
in a NIfTI RAS sform in millimetres. A single slice requires positive Slice
Thickness. Import does not interpolate. Verify expected coverage separately
because a regular subset can still omit slices.

The reader streams Process 14 fragments directly into the decoder.
For [JPEG-LS](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/sect_A.4.3.html)
and [JPEG 2000](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/sect_A.4.4.html),
it borrows a single fragment or joins fragments for one frame at a time.
Each of these frames may contain at most 64 MiB of encoded data and
16,777,216 samples. The codestream must match the DICOM dimensions and
stored precision. JPEG-LS requires one scan and zero error tolerance.
JPEG 2000 requires a raw Part 1 codestream with a reversible wavelet,
no quantization and matching signedness.

All three JPEG families support multiple fragments per frame. The reader accepts an
empty Basic Offset Table or checks the supplied offsets against the decoded
frame boundaries. An Extended Offset Table requires a matching lengths
table, an empty Basic Offset Table and exactly one fragment per frame.
Offsets include item headers. Extended lengths exclude headers and any
trailing DICOM padding byte. See the [encapsulation rules](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/sect_A.4.html)
and [Image Pixel Module](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.7.6.3.html).

The parser supports defined and undefined sequence and item lengths. Limits
include 320 MiB per file, 32,767 slices and 134,217,728 voxels. Unsupported
inputs include near-lossless JPEG-LS, lossy transfer syntaxes, JP2
containers, HTJ2K, big endian,
pixel padding, modality LUTs, localizers, concatenations and irregular
stacks. The parser checks fields used during conversion. It cannot certify
DICOM conformance.

## Export a mask

```sh
ct threshold scan.nii.gz region.nii.gz --cutoff 300
ct seg series/ region.nii.gz region.dcm --algorithm "ct threshold"
```

`ct_dicom::write_seg("series", &mask, "region.dcm", "ct threshold")`
reopens the original source. Provide `manual` for a hand-drawn mask or
a printable ASCII algorithm name up to 64 bytes without backslashes.
Use a nonempty binary mask on the exact original grid, before resampling.
Export requires a consistent positive slice thickness and rejects sources
marked as lossy. Generic segments use local `99CTRUST` codes.
Some consumers may require a specific anatomical vocabulary.

Verify that the mask came from this series. Matching geometry alone cannot
prove provenance. Ordinary import discards source identifiers. SEG retains
study, frame of reference, series and instance references and original
Enhanced CT frame numbers. Patient fields are empty. Keep algorithm names
free of identifying details. Treat masks, images and SEG files as sensitive.

## Restore a mask

Keep the SEG file outside the CT directory. Supply the same source file or
series that the SEG references.

```sh
ct import-seg series/ region.dcm restored.nii.gz
ct measure scan.nii.gz restored.nii.gz --json
ct window scan.nii.gz check.png --mask restored.nii.gz
```

`ct_dicom::read_seg("series", "region.dcm")?` returns a binary volume on
the CT grid. It matches each frame by source instance and, for Enhanced CT,
original frame number. It checks the study, series, frame of reference,
position, orientation, spacing and thickness. Frames can arrive out of
order. Omitted planes become zero. Duplicate destinations within a segment fail.

The reader restores one nonempty segment with native one-bit Explicit VR
Little Endian pixels (OB), shared orientation and pixel measures. Each
frame must identify the segment and one source image with spatial locations
preserved. Fractional, label map and resampled objects are unsupported.
The mask contains no source identifiers or segment descriptions.

## Multiple binary segments

```rust
ct_dicom::write_segments("series", &[first, second], "both.dcm", "manual")?;
let segments = ct_dicom::list_segments("both.dcm")?;
let restored = ct_dicom::read_segment("series", "both.dcm", 2)?;
```

Masks may overlap. Segment Numbers start at one in input order. Each
mask must be nonempty, binary and on the original CT grid. One algorithm
designation applies to all masks. The combined export is limited to
134,217,728 binary samples and 32,767 frames, subject to the parser's
metadata budget. `SeriesReader` also supports `write_segments` and
`read_segment` with CT selection and recursive traversal.

`list_segments` reports encoded frame and foreground voxel counts in
numeric order. Import verifies all frames against the source CT, including
unselected segments. `read_seg` requires a single segment. Use
`read_segment` to select a Segment Number in a file containing several.

### Check a reader's final partial byte

The [synthetic example ZIP](https://github.com/ct-rust/ct-rust/raw/refs/heads/main/ct-cli/tests/fixtures/seg-45.zip)
contains a 5 × 3 × 3 CT series, DICOMDIR, binary SEG and NIfTI reference
files. Check for 37 foreground voxels and a fully selected final row.
See [reader compatibility](https://github.com/ct-rust/ct-rust/blob/main/spec/index.md#reader-compatibility)
for the comparison procedure and the upstream ITK fix.
