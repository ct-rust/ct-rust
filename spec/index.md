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
  above `--cutoff` and zero below. Optional `--upper` excludes values strictly
  above that limit. Both endpoints are inclusive and an equal pair selects
  one exact intensity. Reject reversed bounds before file I/O. These
  operations reject nonfinite inputs before mutating an image. Geometry
  remains unchanged.
- `islands INPUT OUTPUT` filters a binary NIfTI mask on its original grid.
  Use six neighbours in 3D. Only shared faces connect voxels. Require
  exactly one selection mode. `--largest` keeps a single largest component,
  resolving ties by the lowest starting index in x-fastest storage order.
  It fails on an empty mask. `--seed X,Y,Z` keeps the component containing
  a zero-based voxel and fails for background or out-of-bounds coordinates.
  `--min-size N` keeps all components with at least N voxels, where N is a
  positive integer. An all-zero output is valid for this mode. Validate
  the complete binary mask and seed before changing any values.
- `window` uses the [DICOM LINEAR mapping](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.11.2.html)
  on the selected plane or slab. The CLI defaults to grayscale PNG, slice
  floor(depth / 2), center 0 and width 2000. Width 1 gives a step at
  center minus 0.5. Invalid widths, out-of-range indices and nonfinite
  inputs on the selected plane fail. The mapping uses the volume's scaled
  units. The reader cannot infer whether a NIfTI image is calibrated in HU.
- The optional `dicom` feature imports the [documented classic and Enhanced CT subset](../ct-dicom/README.md).
  Each file has a 320 MiB limit, a combined budget of 500,000 elements,
  sequence items and encapsulated pixel items, and a maximum sequence
  depth of 16. Accept native implicit or explicit VR little-endian data,
  RLE Lossless, JPEG Lossless Process 14, JPEG-LS Lossless (.80) and
  JPEG 2000 Lossless (.90). Read Enhanced CT geometry and rescale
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
- `series INPUT [--json]` inventories classic and Enhanced CT by Series
  Instance UID. Use the same input and parser limits as import. Ignore other parseable
  SOP classes. Fail on unreadable or malformed files, unsupported transfer
  syntaxes, duplicate CT SOP instances or inconsistent study, frame of
  reference, Series Number, CT class or dimensions within a series. Bound
  discovery and explicit selection to 65,536 CT files. Do not decode
  pixels during discovery. A listing does not establish importability.
  JSON is an array sorted by numeric `series_number` with missing numbers
  last as null. Return `unique_number`, `kind` (`classic` or `enhanced`),
  `files` and `shape` (columns, rows, sum of declared frames). Exclude UIDs,
  filenames, paths and patient fields. No CT series gives an empty array.
- `import`, `seg` and `import-seg` accept either `--series-number N` or
  `--series-from FILE`. The signed Series Number must identify exactly
  one series. The file selector requires a matching SOP instance in the
  same study and series in the source. Decode only selected CT pixels,
  preserving the existing grid and reference checks. With neither option,
  require one dedicated CT series and reject mixed inputs.
- `series`, `import`, `seg` and `import-seg` accept a CT file, a DICOMDIR
  index or a directory. Read direct regular files by default. `--recursive`
  (`-r`) includes subdirectories, skipping symbolic links and Windows
  reparse points found during traversal. Reject recursive scans exceeding
  32 levels below the input or 131,072 directory entries. Group series
  across the entire tree. Fail if a walk encounters an index. Use the
  DICOMDIR path explicitly for indexed media.
- For an explicit file named `DICOMDIR` (ASCII case insensitive), require
  [Media Storage Directory Storage](https://dicom.nema.org/medical/dicom/current/output/chtml/part04/sect_I.4.html)
  in Explicit VR Little Endian. Follow [directory record offsets](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_F.3.2.2.html)
  from the root through sibling and child links. Reject inconsistent
  file sets, inactive records, invalid offsets, repeated or unreachable
  records, an incorrect last root or duplicate File IDs. Accept at most
  32,767 directory records. Require valid [File ID components](https://dicom.nema.org/medical/dicom/current/output/chtml/part10/sect_8.2.html)
  using the [DICOM media character set](https://dicom.nema.org/medical/dicom/current/output/chtml/part10/sect_8.5.html).
  Open only declared classic and Enhanced CT IMAGE references in the
  PATIENT → STUDY → SERIES hierarchy. Resolve paths relative to the
  index and reject links in referenced CT paths. Check study, series,
  SOP class, SOP instance and transfer syntax against each CT file
  before applying series selection. Do not scan for unlisted files.
- [RLE](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/sect_A.4.2.html)
  requires a single fragment per frame. JPEG frames can span fragments.
  Each fragment must have an even payload length of at least two bytes.
  Follow length-delimited marker segments and coded data to the end of each
  JPEG, JPEG-LS or JPEG 2000 frame. Allow a single trailing
  zero pad byte in the last item. No item may contain parts of two frames.
  Check the Basic Offset Table when present against actual frame starts,
  counting from the first fragment's item tag and including item headers.
  An empty Basic Offset Table is valid. Extended offsets and lengths must
  appear together, with one entry per frame, one fragment per frame and
  an empty Basic Offset Table. Verify lengths excluding item headers and
  DICOM padding. Reject missing, surplus and inconsistent pixel items.
- For JPEG-LS and JPEG 2000, bound each frame to 64 MiB of encoded data
  and 16,777,216 samples. Require one full-resolution component, matching
  dimensions and Bits Stored. Decode JPEG-LS bit patterns with one scan and
  NEAR zero. Require a raw JPEG 2000 Part 1 stream with matching signedness,
  reversible coding and no quantization. Reject .81, .91, JP2 and HTJ2K.
  Apply DICOM sign extension and per-frame HU scaling before sorting.
- `resample INPUT OUTPUT --spacing S` outputs an isotropic RAS+ sform
  with positive spacing S in mm. Use the coded sform, falling back to a
  coded qform when absent. Convert known spatial units to mm. Reject
  singular transforms, uncalibrated grids and nonfinite data. The origin
  is the lower world-coordinate bound of input voxel centres. Round each
  axis extent up to whole intervals. Inverse-map output centres with
  trilinear interpolation or nearest neighbour (`--labels`, ties up).
  Replicate the edge within half a voxel and use `--fill` beyond it.
  Defaults are −1000 for intensities and zero for labels.
- `seg SOURCE MASK OUTPUT --algorithm NAME` exports a native, one-bit
  binary DICOM SEG. Each repeated `--add-mask FILE` adds a segment.
  Require every mask to be nonempty and binary with identical shape
  and geometry, consistent positive source thickness and no indication of
  prior lossy compression. Use `manual` for hand-drawn masks. Other names
  identify an automatic algorithm. Pack bits least significant first
  continuously across frames and segments. Pad the entire field to even
  byte length. Assign Segment Numbers from one in argument order and
  encode one frame per source plane per segment. Preserve overlap. Use one
  algorithm designation and generic labels. Limit all masks together to
  134,217,728 samples and 32,767 frames within the file metadata budget.
  Set Synthetic Data (0008,001C) to `YES` if any source instance declares
  `YES`. Otherwise omit the attribute.
  Use local `99CTRUST` codes for generic regions. See the policy below.
- `segments FILE --json` lists `segment_number`, `frames` and
  `foreground_voxels` for each binary segment in numeric order. Count
  only encoded samples and ignore field padding. Omit labels, paths
  and UIDs. Listing does not establish CT correspondence.
- `import-seg SOURCE SEGMENTATION OUTPUT` restores one nonempty binary
  segment as a NIfTI mask. Require `--segment-number N` for multiple
  segments. Require unique Segment Numbers from 1 through the number
  of segments, independent of sequence order. Accept native one-bit Explicit VR Little Endian
  SEG with OB Pixel Data, shared orientation and pixel measures, and one
  referenced CT series. Check study and frame of reference, dimensions,
  spacing, orientation and slice thickness against the original CT.
  Each frame, including those of other segments, must identify a declared
  segment and one listed source instance,
  declare preserved spatial locations and match the source position.
  Use original one-based frame numbers for Enhanced CT. Reject duplicate
  destinations within each segment. Decode the contiguous bit stream in
  file order, placing selected frames on the source grid and filling
  omitted planes with zeros.
  Discard identifiers and segment descriptions in the output.
- `window --plane xy|xz|yz` chooses horizontal and vertical voxel axes.
  The remaining axis selects the slice. The default is XY. No interpolation,
  pixel aspect correction or anatomical direction labelling occurs.
  `--slab N` takes N consecutive slices starting at the zero-based `--slice`.
  Defaults are one slice and a centered slab, rounding the start upwards.
  `--projection max|min|mean` combines original intensities before windowing
  and defaults to maximum. Invalid ranges and nonfinite selected voxels fail.
  `--mask MASK` takes a binary NIfTI mask with identical shape and spatial
  metadata and writes an RGB PNG. Highlight a pixel if any sample in its
  slab is selected, regardless of the intensity projection. Average the
  windowed gray value with orange (255, 112, 48) per channel, rounding down.
  The synthetic viewer uses the same tint for samples at or above 300 HU
  or within the inclusive 300–700 HU range. Check each sample before
  projection so the mean alone cannot trigger a highlight.
- `locate MASK` requires a nonempty binary mask. Report foreground `count`,
  inclusive `min_voxel` and `max_voxel` and unweighted `centroid_voxel`
  using zero-based x, y, z indices. Average voxel centres over all selected
  regions. A centroid can be fractional or lie outside the selection.
  Map the centroid to `centroid_ras_mm` using the coded sform, or the
  coded qform if the sform is absent. Unknown units, missing calibration
  or an invalid chosen transform yield unavailable physical coordinates
  while preserving the voxel results. `--json` uses the five keys above,
  three-element coordinate arrays and null for unavailable coordinates.
- `crop INPUT MASK OUTPUT [--margin N]` uses the same inclusive bounds.
  Require identical shape and geometry. Expand by N voxels per face,
  default zero, clipping to the input without padding. Copy all samples
  inside the box in storage order, including background. Preserve spacing
  and units. For each coded sform and qform independently, transform the
  lower corner to obtain the new origin in native units, retaining its
  linear part and code. Reject invalid coded transforms and nonfinite
  output origins. With no coded transforms, crop by index and leave the
  geometry uncoded. Cropping changes the grid used for SEG export.
- `uncrop-mask CROPPED ORIGINAL OUTPUT [--margin N]` restores a binary mask
  on the original full grid. Recompute the box from the nonempty mask
  used to define the crop and its margin, default zero. Validate the
  cropped shape and all spatial metadata against the expected crop before
  replacing the entire box. Preserve additions in the margin, clear
  deleted voxels and leave zeros outside. An empty edited mask is valid.
  Uncoded grids use index placement only. The caller must verify provenance.
- `compare REFERENCE CANDIDATE` requires two binary masks with identical
  dimensions and spatial metadata. Count foreground `intersection`, `union`,
  `reference_only` and `candidate_only`. `difference` is the sum of the two
  exclusive counts. For intersection I and union U, `dice` is 2I / (U + I)
  and `jaccard` is I / U. Both scores are unavailable when both masks are
  empty and zero when exactly one is empty. `--json` returns these seven
  fields with null for unavailable scores. `--difference MASK` writes a
  binary mask of all voxels selected in exactly one input. Report only
  after a requested output succeeds. Differences do not change exit status.
- `measure INPUT MASK` requires identical shapes and spatial metadata and a
  nonempty binary mask. Selected intensities must be finite. Report count,
  minimum, maximum, mean, corrected sample standard deviation and volume in
  mm³. Voxel volume uses the absolute determinant of the sform linear part
  when coded, otherwise the product of voxel spacing. Convert metres, mm or
  micrometres to mm. Unknown units or invalid voxel volume yield unavailable
  volume. One voxel yields unavailable sample deviation. With `--json`,
  unavailable values become null. Keys are `count`, `min`, `max`, `mean`,
  `sample_stddev` and `volume_mm3`.
- Bare `ct fake` and `ct-cli fake` print the same long help as `fake --help`
  on standard output, return success and leave the filesystem untouched.
  With generation options, `fake` builds a synthetic cylinder with eight tapered inserts, a line
  pattern, and seeded integer noise from −8 to +8 simulated HU. The default shape is 128 × 128 × 64 with
  1 mm spacing, seed zero and output `phantom.nii.gz`. No external data
  or random device is needed to generate the values.
- `fake --dicom DIR` and `--output` are mutually exclusive. Generate only
  the built-in phantom. Require a new directory under an existing parent.
  Write one uncompressed Explicit VR Little Endian classic CT instance per
  slice, starting at `CT/IM000001`. Use signed 16-bit HU with slope 1,
  intercept 0, 1 mm spacing and LPS directions that preserve the identity
  RAS grid. Set Synthetic Data (0008,001C) to `YES`. Generate fresh study,
  series, frame of reference, instance and index UIDs and use UTC timestamps.
  Stage all files before creating the destination. Publish `DICOMDIR` last,
  with one patient, study and series and at most 32,764 image records.
- Running `ct` or `ct-cli` without arguments prints the same help as
  `--help` to standard output and exits with status 0. Help examples use
  the invoked binary's name. Each subcommand has a usage example.
- `info INPUT --json` writes one JSON object. The `shape` and `spacing`
  arrays use x, y, z order. The `units` field is `m`, `mm`, `µm` or null
  for unknown spatial units. Nonfinite spacing values become null. Other
  fields are `voxel_count`, `min`, `max` and `mean`. The report omits paths
  and source identifiers. Default text output is unchanged.
- Validate numeric options before reading a volume. All floating-point
  arguments must be finite. Spacing and slab size must be positive, and
  window width must be at least 1. Invalid values are argument errors.
  Slice and slab checks that depend on the selected plane are execution
  errors and report the valid range for that volume.
- CLI status codes are 0 for success or help, 1 for execution failures,
  and 2 for argument errors. `info` prints dimensions, spacing, minimum,
  maximum, and mean to standard output. `series`, `measure`, `locate` and `compare`
  print to standard output. Commands producing only files are quiet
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

Test the [synthetic CT and SEG sample](https://github.com/ct-rust/ct-rust/raw/refs/heads/main/ct-cli/tests/fixtures/seg-45.zip)
in the intended reader. Unpack the ZIP, load the images in `study/CT`, then
load `mask.dcm` with those images. Expect 12, 12 and 13 selected voxels in
source slice order. All five voxels in the last row of the last slice are
selected. The ZIP includes `mask.nii` for comparison and a text grid in
`README.txt`. Run these commands from the extracted folder.

```sh
ct segments mask.dcm --json
ct import-seg study/DICOMDIR mask.dcm restored.nii
ct compare mask.nii restored.nii --json
```

Expect `foreground_voxels` of 37, `difference` of 0 and `dice` of 1.
An earlier 5 × 3 × 3 fixture returned only 32 selected voxels in SimpleITK
2.6.0 with GDCM. Both 32 × 32 × 3 fixtures read correctly.

[SimpleITK 2.6.0 selects ITK 5.4.8 by default](https://github.com/SimpleITK/SimpleITK/blob/v2.6.0/SuperBuild/External_ITK.cmake#L71-L74).
Its [single-bit decoder](https://github.com/InsightSoftwareConsortium/ITK/blob/v5.4.8/Modules/IO/GDCM/src/itkGDCMImageIO.cxx#L368-L387)
processes only complete bytes. For 45 voxels that decodes 40 and leaves
the last five undecoded. [ITK change 6639](https://github.com/InsightSoftwareConsortium/ITK/pull/6639)
handles the partial byte. Check the actual reader build with the sample
because the ITK version can vary.

CT follows the [native multi-frame packing rule](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_8.html).
Frames share bytes, and only the complete Pixel Data field receives padding.
The [Rust tests](../ct-cli/tests/interop.rs) check the encoded bits through
an independent DICOM reader for all 16 possible remainders modulo 16.
They also set the unused bits to one and verify that the restored mask
and foreground count stay unchanged.
