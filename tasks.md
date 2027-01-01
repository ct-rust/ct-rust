# CT Rust feature assessment

## Pure Rust migration

The [pure Rust requirement](spec/index.md#pure-rust-requirement) applies
to new work and existing implementations. The [viewer UI/UX exception](spec/index.md#viewer-uiux)
allows SvelteKit 3, TypeScript 7.1 and LilyDesignSystem. Keep the current
viewer stack and its display tests. The seven crates use Rust.
The locked, all-feature Cargo graph declares no native `links` packages.
That check alone cannot detect every foreign dependency or build step.

| Priority | Current use | Recommended Rust rewrite and acceptance check | Effort |
| --- | --- | --- | --- |
| P0 | Python in `bin/test-nibabel` and `bin/test-dicom` drives scientific libraries and native converters in CI. | Port fixture generation and assertions to Rust integration tests. Keep independently derived expected bytes, affines, voxel values and source references to catch errors shared by readers and writers. Cover the small SEG discrepancy. Remove Python and converter setup from CI once coverage is preserved. | Medium |
| P0 | Python in `bin/package` and `bin/test-packages` builds and verifies releases. | Create a Rust `xtask` for archives, manifests, checksums and package tests. Select pure Rust compression backends. Verify binaries, permissions and hashes for all five targets, then remove Python setup and JSON checks from the workflow. | Medium |
| P1 | Shell scripts and Make targets coordinate CI, APT and Pages. | Move orchestration into the same Rust tool. Check signed repository installation and Pages export with temporary local repositories. Keep required distribution metadata such as the Homebrew formula generated from Rust. | Medium |

For each new Rust dependency, inspect enabled features, build scripts and the
target-specific dependency graph. Prefer an existing pure Rust crate when
it meets the format and testing requirements. Record any remaining gap
and a Rust rewrite recommendation here.

## Recommendation

Build a reliable path from one scanner series to a measured region, using the
existing NIfTI model and command line. At the start of this review, CT Rust
required a converted volume, displayed only an x-y slice and summarized all
voxels together. A threshold mask could be saved but could not answer how
large the selected region was or what intensities it contained.

| Evidence from CT software | Gap and decision |
| --- | --- |
| [3D Slicer DICOM](https://slicer.readthedocs.io/en/latest/user_guide/modules/dicom.html) organizes instances by series. [dcm2niix](https://github.com/rordenlab/dcm2niix) provides broad DICOM conversion. | Highest priority. Import a narrow, testable subset into the existing volume type. Expand format coverage with pure Rust codecs. Never infer slice order from filenames. |
| [OHIF multiplanar reconstruction](https://docs.ohif.org/user-guide/viewer/mpr/) and [Weasis projections](https://weasis.org/en/tutorials/mip/) demonstrate views through a volume and across contiguous slices. | High value with modest implementation cost. Start with three voxel planes and bounded projections. Avoid anatomical labels until we can resample into patient axes. |
| [Slicer segment statistics](https://slicer.readthedocs.io/en/latest/user_guide/modules/segmentstatistics.html) combines mask size with intensity statistics. | Close the loop on threshold masks. Check registration, measure intensity variation and account for voxel volume. Offer JSON for repeatable experiments. |

## Implemented priorities

- [x] P0. Add optional `ct-dicom` and `ct import` for single-frame classic CT
  Part 10 files using native Explicit VR Little Endian. Validate series,
  geometry, stored bits and per-slice scaling. Reject mixed, duplicate,
  nonuniform, unsupported and truncated input before creating output.
- [x] P1. Extend `ct window` to XY, XZ and YZ planes with max, min and mean
  projections over explicit slabs. Preserve the existing default behavior.
- [x] P1. Add mask statistics to `ct-process` and `ct measure` with count,
  physical volume when calibrated, range, mean, sample standard deviation and
  optional JSON. Test empty, misaligned and nonbinary masks.
- [x] P1. Verify CLI workflows with synthetic data and independent geometry
  checks. Update the wrapper, CI, specification, READMEs and Pages guide.

## Verification

- [CLI integration tests](ct-cli/tests/import.rs) cover shuffled filenames,
  sagittal slices, signed 12-bit storage, per-slice scaling, NIfTI geometry,
  projected pixels, mask statistics and rejection without partial output.
- [Independent checks](bin/test-nibabel) use a second fixture generator,
  oblique unsigned 16-bit slices, NiBabel for output geometry and NumPy for
  statistics. Run with `uv run --with nibabel python bin/test-nibabel`.
- [Viewer tests](ct-rust.github.io/tests/viewer.mjs) exercise the same three
  storage planes and nine-slice projections on the seeded phantom.
- These are synthetic software tests. Real-world scanner interoperability
  and clinical performance have not been established.

## Follow-up implementation

- [x] P2. Add implicit VR, classic and [Enhanced CT](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_A.38.html),
  shared and per-frame transforms, RLE Lossless and JPEG Lossless Process 14.
  [dicom-pixeldata](https://docs.rs/dicom-pixeldata/latest/dicom_pixeldata/)
  offers broader codec support. It was unavailable in the offline build.
  This version uses `jpeg-decoder` with a bounded Part 10 reader and
  [DICOM RLE](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_G.html)
  decoder. Require one fragment per frame and reject unsupported syntaxes.
- [x] P2. Add isotropic RAS+ resampling with linear interpolation for CT
  and nearest neighbour for labels. Compare oblique, tilted, anisotropic
  data with SciPy and test reflected axes and singular transforms.
- [x] P3. Define the [metadata policy](spec/index.md#dicom-seg-metadata-policy)
  and export one [binary segment](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.20.2.html)
  with [source references](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_A.51.5.html).
  Retain original frame numbers after sorting. Reject masks on other grids.
- [x] Exercise eight classic and Enhanced CT input combinations, including
  per-frame scaling, and test malformed sequences and padding rejection in
  [bin/test-dicom](bin/test-dicom). Compare three classic series with GDCM
  through SimpleITK. Check binary SEG packing across frame boundaries.
- [ ] Resolve the [small SEG readback discrepancy](spec/index.md#reader-compatibility).
  SimpleITK 2.6.0 agrees for both 32 × 32 × 3 masks and drops the last five
  selected voxels in a 5 × 3 × 3 mask. NumPy confirms the encoded bits.
  Preserve contiguous frame packing while investigating consumer support.
- [ ] Replace the pending dcm2niix and pydicom comparisons in
  [CI](.github/workflows/ci.yml) with independent Rust checks for image
  geometry, intensity calibration, SEG pixel data and frame references.
- [ ] Before adding more codecs, expand the independent corpus with
  multi-fragment, JPEG-LS and JPEG 2000 fixtures. Test SEG round trips in
  a viewer against the referenced images. Keep network archive access and
  diagnostic automation outside this local research toolkit.

## Implementation references

Use the DICOM [file format](https://dicom.nema.org/medical/dicom/current/output/chtml/part10/chapter_7.html),
[data element encoding](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_7.html),
[pixel representation](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_8.html),
[CT rescale rules](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.2.html)
and [image plane geometry](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.7.6.2.html).
Cross-check axis order and transforms against NiBabel's
[DICOM orientation](https://nipy.org/nibabel/dicom/dicom_orientation.html)
and [NIfTI affines](https://nipy.org/nibabel/nifti_images.html).
