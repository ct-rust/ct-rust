# ct-dicom

Read a regular classic or Enhanced CT series into a `ct_core::Volume`.
Export one binary mask as a DICOM Segmentation Storage object. This is
research software with no clinical validation.

```rust
let volume = ct_dicom::read("series")?;
println!("{:?}", volume.shape());
```

## Import

Use `ct import series/ scan.nii.gz` for a dedicated directory or
`ct import scan.dcm scan.nii.gz` for one file. Every regular file directly
in the directory must belong to the series. Keep outputs outside it.

| Input | Supported subset |
| --- | --- |
| Object | DICOM Part 10, classic CT Image Storage or Enhanced CT Image Storage, matching file and dataset SOP UIDs |
| Native pixels | Implicit or Explicit VR Little Endian, OW pixel data |
| Compressed pixels | RLE Lossless or JPEG Lossless Process 14 (.57 or .70), one fragment per frame, empty or matching Basic Offset Table |
| Samples | Single-energy, biped MONOCHROME2, 16 bits allocated, 12–16 stored, signed or unsigned |
| Geometry | One study, series and frame of reference, unique instances and frames, uniform orientation and pixel spacing, regular positions including linear gantry tilt |
| Calibration | Slope and intercept for every frame. Enhanced CT requires HU. Classic CT may imply HU under the [CT Image Module](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.2.html). |

Enhanced CT uses shared and per-frame functional groups for orientation,
position, pixel measures and intensity transforms. The reader orders frames
by position along the slice normal and preserves their complete displacement
in a NIfTI RAS sform in millimetres. A single slice requires positive Slice
Thickness. Import does not interpolate. Verify expected coverage separately
because a regular subset can still omit slices.

The parser supports defined and undefined sequence and item lengths. Limits
include 320 MiB per file, 32,767 slices and 134,217,728 voxels. Unsupported
inputs include JPEG-LS, JPEG 2000, multi-fragment frames, big endian,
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
marked as lossy. The single generic segment uses local `99CTRUST` codes.
Some consumers may require a specific anatomical vocabulary.

Verify that the mask came from this series. Matching geometry alone cannot
prove provenance. Ordinary import discards source identifiers. SEG retains
study, frame of reference, series and instance references and original
Enhanced CT frame numbers. Patient fields are empty. Keep algorithm names
free of identifying details. Treat masks, images and SEG files as sensitive.
