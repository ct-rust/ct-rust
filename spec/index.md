# CT volume and CLI behavior

## Pure Rust requirement

Implement CT Rust in **pure Rust**, with the [viewer UI/UX exception](#viewer-uiux)
below. The requirement covers every crate and feature, the CLI, codecs,
image processing, synthetic data, examples, tests, benchmarks, build scripts,
packaging and release automation. Do not use Python, C or C++.

- Choose pure Rust dependencies. Check transitive dependencies, build
  scripts and feature flags on each supported target. Do not introduce
  native libraries, foreign-function bindings, embedded interpreters or
  subprocesses that implement project functionality in another language.
  Keep the workspace ban on unsafe Rust.
- If a feature needs a language outside its permitted stack, document the need in
  [tasks.md](../tasks.md#pure-rust-migration) before implementation.
  Assess existing Rust crates, the scope of a Rust rewrite, correctness
  and portability risks, effort and how to verify equivalent results.
  Recommend a Rust implementation or defer the feature if none is viable.
  An assessment does not authorize a non-Rust implementation.
- Distinguish project code from the Rust toolchain, platform system APIs
  and external distribution formats. Keep project logic in Rust even when
  a package manager or hosting service requires its own manifest syntax.
  Generate required manifests from Rust where logic is needed.

### Viewer UI/UX

Viewers may use **SvelteKit 3, TypeScript 7.1 and LilyDesignSystem** for
the user interface, accessibility, interactions and browser rendering.
This includes display-only windowing and slab projections, viewer tests
and the tooling needed to build the UI. These uses require no Rust rewrite
assessment.

Keep CT file I/O, reusable image processing, quantitative measurements
and data export in Rust. The viewer stack must remain independent of the
Rust library and CLI build.

## Volume, formats and commands

- The in-memory model is a single 3D grid with float32 intensities. Each
  dimension is in 1–32767, with a total limit of 134,217,728 voxels.
  Values are stored at `x + width * (y + height * z)`. Indexing starts at zero.
- The NIfTI reader accepts single-file [NIfTI-1](https://afni.nimh.nih.gov/pub/dist/doc/nifti/nifti1_h.pdf)
  with three dimensions, signed or unsigned 8/16/32/64-bit integer or 32/64-bit
  floating-point samples, and either byte order. The voxel offset must be an
  integer from 352 through 16 MiB. The input stream must end after the voxel array.
  The filename must end in `.nii` or `.nii.gz`. The latter selects gzip.
- The reader uses the nifti crate to convert scaled intensities to float32.
  Float64 and large integers can lose precision. The writer uses float32,
  unit slope, and zero intercept. Spacing, spatial units, qform and sform
  fields are carried through. No resampling or reorientation is performed.
  Output uses a temporary file in the destination directory and refuses
  existing paths. Conversion drops extensions and nonspatial metadata.
- `stats` returns the minimum, maximum, and arithmetic mean over all voxels.
  `normalize` maps the minimum to zero and the maximum to one. Constant
  images become zero. `threshold` returns a float32 mask with one at or
  above the cutoff and zero below. These operations reject nonfinite inputs
  before mutating an image. Geometry remains unchanged.
- `window` uses the [DICOM LINEAR mapping](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.11.2.html)
  on the selected plane or slab. The CLI writes grayscale PNG, defaults to slice
  floor(depth / 2), center 0 and width 2000. Width 1 gives a step at
  center minus 0.5. Invalid widths, out-of-range indices and nonfinite
  inputs on the selected plane fail. The mapping uses the volume's scaled
  units. The reader cannot infer whether a NIfTI image is calibrated in HU.
- The optional `dicom` feature imports the [documented classic and Enhanced CT subset](../ct-dicom/README.md).
  Each file has a 320 MiB limit, a budget of 500,000 elements and sequence
  items and a maximum sequence depth of 16. Accept native implicit or
  explicit VR little-endian data, RLE Lossless and JPEG Lossless Process 14
  with one fragment per frame. Read Enhanced CT geometry and rescale
  transforms from shared or per-frame functional groups. Reject ambiguous
  definitions. Sort frames by the dot
  product of Image Position (Patient) and the normalized cross product of the
  two Image Orientation (Patient) directions. The squared lengths and dot
  product must match an orthonormal basis within 0.00001. Orientations must
  match within the same tolerance per component. Slice spacing comes from
  the end positions divided by the number of intervals. The sform retains
  the entire step vector, including linear gantry tilt. Each position must
  match the resulting regular grid within 0.01 mm or 1% of slice spacing,
  whichever is smaller, per axis. For one slice, use positive Slice Thickness.
  Convert LPS to RAS by negating the first two affine rows. Save the scanner
  sform in mm. Apply each frame's slope and intercept once after unpacking its
  signed or unsigned stored values. DICOM conversion errors omit tag values.
- `resample INPUT OUTPUT --spacing S` outputs an isotropic RAS+ sform
  with positive spacing S in mm. Use the coded sform, falling back to a
  coded qform when absent. Convert known spatial units to mm. Reject
  singular transforms, uncalibrated grids and nonfinite data. The origin
  is the lower world-coordinate bound of input voxel centres. Round each
  axis extent up to whole intervals. Inverse-map output centres with
  trilinear interpolation or nearest neighbour (`--labels`, ties up).
  Replicate the edge within half a voxel and use `--fill` beyond it.
  Defaults are −1000 for intensities and zero for labels.
- `seg SOURCE MASK OUTPUT --algorithm NAME` exports one native, one-bit
  binary DICOM SEG. Require a nonempty binary mask with identical shape
  and geometry, consistent positive source thickness and no indication of
  prior lossy compression. Use `manual` for hand-drawn masks. Other names
  identify an automatic algorithm. Pack bits least significant first
  continuously across frames. Pad the entire field to even byte length.
  Use local `99CTRUST` codes for a generic region. See the policy below.
- `window --plane xy|xz|yz` chooses horizontal and vertical voxel axes.
  The remaining axis selects the slice. The default is XY. No interpolation,
  pixel aspect correction or anatomical direction labelling occurs.
  `--slab N` takes N consecutive slices starting at the zero-based `--slice`.
  Defaults are one slice and a centered slab, rounding the start upwards.
  `--projection max|min|mean` combines original intensities before windowing
  and defaults to maximum. Invalid ranges and nonfinite selected voxels fail.
- `measure INPUT MASK` requires identical shapes and spatial metadata and a
  nonempty binary mask. Selected intensities must be finite. Report count,
  minimum, maximum, mean, corrected sample standard deviation and volume in
  mm³. Voxel volume uses the absolute determinant of the sform linear part
  when coded, otherwise the product of voxel spacing. Convert metres, mm or
  micrometres to mm. Unknown units or invalid voxel volume yield unavailable
  volume. One voxel yields unavailable sample deviation. With `--json`,
  unavailable values become null. Keys are `count`, `min`, `max`, `mean`,
  `sample_stddev` and `volume_mm3`.
- `fake` builds a synthetic cylinder with eight tapered inserts, a line
  pattern, and seeded integer noise from −8 to +8 simulated HU. The default shape is 128 × 128 × 64 with
  1 mm spacing, seed zero and output `phantom.nii.gz`. No external data
  or random device is needed to generate the values.
- CLI status codes are 0 for success or help, 1 for execution failures,
  and 2 for argument errors. `info` prints dimensions, spacing, minimum,
  maximum, and mean to standard output. `measure` prints to standard output. File-writing commands are quiet
  on success. Errors go to standard error.

## DICOM SEG metadata policy

Ordinary import discards source identifiers when returning a volume.
SEG export reopens the specified source. It retains Study Instance UID,
Frame of Reference UID, referenced Series and SOP Class/Instance UIDs,
one-based source frame numbers where applicable, and spatial calibration.
The exporter assigns fresh instance, series and dimension organization UIDs.
It records the current UTC content date and time, software version, and
the caller's algorithm designation. Patient and study descriptive fields
are empty. No private attributes, names, accession numbers, paths or source
pixel values are copied. References and masks are linkable and must be
handled as sensitive data. This is not a de-identification procedure.
The caller must verify provenance. Identical geometry cannot establish
that a NIfTI mask belongs to a specific person or study.

### Reader compatibility

Verify SEG files in the intended reader before relying on the mask.
SimpleITK 2.6.0 with GDCM read both 32 × 32 × 3 test masks correctly.
On a 5 × 3 × 3 mask, it returned zero for the last five selected voxels.
The bytes in the file matched NumPy's little-endian packed mask, including
those five bits. The writer follows the [native multi-frame packing rule](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_8.html)
and keeps the frames contiguous. Use `bin/test-dicom --gdcm` to reproduce
the comparison. The discrepancy remains open.
