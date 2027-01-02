# CT Rust feature assessment

## Release 0.2.0

- [ ] Verify the seven Rust packages and publish the five target archives,
  Debian packages, checksums, Homebrew formula, Scoop manifest and
  Chocolatey package on GitHub. Deploy the updated Pages site.
- [ ] Confirm the Homebrew install on Apple Silicon and Intel. Publish
  `ct-rust/scoop-bucket` and test the Windows x64 manifest.
- [ ] Obtain rights to the [existing `ct` crate name](https://docs.rs/ct/0.1.0/ct/)
  or agree on an alternative before publishing the wrapper to crates.io.
- [ ] Configure a persistent CT signing key for the APT feed. Keep
  the disposable test key confined to installation tests.

## Lossless compressed CT

- [x] Build a synthetic cross-codec corpus of signed and unsigned 12–16 bit
  ramps, extrema and repeated values. Compare each decoded sample with the
  input before enabling a new transfer syntax.
- [x] Evaluate [JPEG-LS Lossless .80](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/sect_A.4.3.html)
  and [JPEG 2000 Lossless .90](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/sect_A.4.4.html).
  Use `j2k-jpegls` for its preallocation limit and `pure_jpeg2k` for its
  reversible-only mode and expected layout. Use independent Rust encoders
  from `pure_jpegls` and `j2k-native` in tests. Disable native, parallel,
  legacy and SIMD options.
- [x] Exercise classic and Enhanced CT with real frame boundaries, byte
  padding, offset tables, sign extension, HU scaling, series discovery and
  SEG references. Reject damaged, inconsistent or lossy streams without
  creating an output file.

## Documentation

- [x] Publish the [SvelteKit viewer](https://ct-rust.github.io/) from
  [ct-rust/ct-rust.github.io](https://github.com/ct-rust/ct-rust.github.io).
  [Verify the deployment](https://github.com/ct-rust/ct-rust.github.io/actions/runs/53307191719/job/165086334176)
  including the phantom, Windows install command and SEG sample download.
- [x] Exercise the production viewer in Chrome at 1280 and 375 pixels.
  Check the canvas, slice controls, overlay and matching CLI output.

## Windows distribution

- [x] Reproduce Chocolatey v0.1.1 and [verify the public feed](https://github.com/ct-rust/ct-rust/actions/runs/53310382411/job/165095981234)
  against the submitted archive and the Windows ZIP without running it.
- [ ] Investigate the [v0.1.1 scan note](https://community.chocolatey.org/packages/ct/0.1.1#virus).
  Record the exact findings for both hashes and request vendor review if
  warranted. Follow the [moderation checklist](packaging/README.md#review-a-chocolatey-scan)
  before recommending installation or submitting a new community package.
- [ ] Track [WinGet review](https://github.com/microsoft/winget-pkgs/pull/525948)
  and submit the verified version update after the initial listing is resolved.

- [x] Build Chocolatey `ct` and WinGet `ct-rust.ct` from the same verified
  Windows x64 release ZIP. Keep the tagged assets unchanged.
- [x] Exercise installation, `ct fake` help, image generation, inspection
  and removal through each package manager on [Windows x64](https://github.com/ct-rust/ct-rust/actions/runs/53298845505/job/165059843948).
- [x] Submit [WinGet v0.1.1](https://github.com/microsoft/winget-pkgs/pull/525948).
- [x] Submit [Chocolatey `ct` v0.1.1](https://github.com/ct-rust/ct-rust/actions/runs/53304009256/job/165076659011)
  to the community repository.
- [x] Reproduce the Windows-tested Chocolatey package byte for byte on
  macOS and [Linux](https://github.com/ct-rust/ct-rust/actions/runs/53304712743/job/165078832240).
  Compare the whole archive with the expected package
  so extra install scripts and untracked entries fail verification.
- [x] Test the installed `ct fake` with an existing phantom, and check the
  resulting volume dimensions through the CLI's JSON interface.
- [x] Probe each public catalog on a clean Windows runner. Report an
  unavailable version separately from network or installation failures.
  Install, test and uninstall the exact version when it is available.
- [x] Verify [Chocolatey installation by version](https://github.com/ct-rust/ct-rust/actions/runs/53304705957/job/165078190825)
  against the community feed, including smoke tests and removal.
- [x] Test plain `choco install ct` independently of the version-specific
  download. The [initial public check](https://github.com/ct-rust/ct-rust/actions/runs/53305908423/job/165081978268)
  found only the version-specific download.
- [ ] Confirm the default Chocolatey install and the public WinGet install
  after moderation.

## Pure Rust migration

The [pure Rust requirement](spec/index.md#pure-rust-requirement) applies
to new work and existing implementations. The [viewer UI/UX exception](spec/index.md#viewer-uiux)
allows SvelteKit 3, TypeScript 7.1 and LilyDesignSystem. Keep the current
viewer stack and its display tests. The seven product crates and private
[xtask](xtask/src/main.rs) use Rust.

- [x] P0. Replace Python fixtures and scientific library comparisons with
  [Rust integration tests](ct-cli/tests/interop.rs). Use a separate DICOM
  reader for SEG metadata, exact expected bits, independent NIfTI byte
  offsets and analytic predictions for resampling and region statistics.
- [x] P0. Generate and verify all five release targets, both Debian archives,
  Chocolatey, Scoop and Homebrew with [Rust packaging](xtask/src/package.rs).
  Use the Rust backend for DEFLATE. Remove Python from both workflows.
- [x] P0. Provide a local [Homebrew tap](https://docs.brew.sh/Taps) for
  checkout installs before a public tap exists. Exercise tap, install,
  and formula tests with a local archive. Prepare the public formula
  separately and check its release dependencies before publication.
- [x] Confirm `brew install ct-rust/tap/ct`, `brew test`, bare CLI help
  and DICOM import from the [public Homebrew tap](https://github.com/ct-rust/homebrew-tap/actions/runs/53293242763)
  on a fresh Mac. Test [recovery from a cached empty tap](https://github.com/ct-rust/homebrew-tap/actions/runs/53293867108/job/165044170458)
  and verify all four archive digests against the release.
- [x] P1. Move CI, APT and Pages orchestration into Rust. Keep Make targets
  as command aliases. Verify the Pages bundle and use the optional Rust
  OpenPGP library for disposable APT signing keys.
- [x] Confirm [Windows installation with Chocolatey](https://github.com/ct-rust/ct-rust/actions/runs/53292265589/job/165039172566)
  and [signed Debian installation](https://github.com/ct-rust/ct-rust/actions/runs/53293415967)
  on amd64 and arm64. Include explicit parent directory entries for dpkg
  and check their ordering and permissions during package validation.

Production APT signing still delegates to the operator's GnuPG keyring.
The test signer avoids that dependency. For a fully Rust production
signing path, evaluate a Rust OpenPGP provider that supports the existing
key storage and hardware-backed signing workflow without exporting
private keys. Verify both signatures with APT before replacing the signer.
The work depends on the deployment's key provider.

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
| [3D Slicer Islands](https://slicer.readthedocs.io/en/latest/user_guide/modules/segmenteditor.html#islands) lets users isolate connected regions in a mask. | A threshold can select several disconnected objects. Support a bounded intensity range and isolate regions by face connectivity before measuring or exporting. Apply the same filtering to imported binary SEG masks. |
| [Slicer segment statistics](https://slicer.readthedocs.io/en/latest/user_guide/modules/segmentstatistics.html) reports the centroid in RAS coordinates. [Crop Volume](https://slicer.readthedocs.io/en/latest/user_guide/modules/cropvolume.html) extracts a region of interest. | Locate a mask without loading the intensity scan. Crop the image and mask to the same voxel bounds, retaining their coded spatial transforms and original samples. |
| ITK supports [placing a region on a destination grid](https://docs.itk.org/projects/doxygen/en/stable/classitk_1_1PasteImageFilter.html) and [measuring segmentation overlap](https://docs.itk.org/projects/doxygen/en/stable/classitk_1_1LabelOverlapMeasuresImageFilter.html). | Restore cropped binary masks on the source grid before SEG export. Compare masks by exact voxel counts and Dice and Jaccard scores, with an optional mask of changed voxels. |

## Implemented priorities

- [x] Make both CLI entry points print help successfully with no arguments.
  Test the synthetic workflow printed by help, give every subcommand an
  example and document input and output formats.
- [x] Support `info --json` alongside `measure --json`. Reject invalid numeric
  options before file I/O and report slice bounds for the selected plane.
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
- [Independent checks](ct-cli/tests/interop.rs) cover oblique unsigned
  16-bit slices, output geometry, scaling and sample statistics. Run
  `cargo test --locked -p ct-cli --test interop`.
- [Viewer tests](ct-rust.github.io/tests/viewer.mjs) exercise the same three
  storage planes and nine-slice projections on the seeded phantom.
- These are synthetic software tests. Real-world scanner interoperability
  and clinical performance have not been established.

## Follow-up implementation

- [x] Make bare `ct fake` and `ct-cli fake` show long help and exit 0
  without touching `phantom.nii.gz`. Keep generation with explicit options,
  preserve existing files and explain how to choose a new output.

- [x] Support several binary segments in one DICOM SEG. Preserve overlap
  and use [Segment Numbers](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.20.2.4.html)
  and [per-frame references](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.20.3.html)
  independent of sequence order. Add `seg --add-mask`, `segments --json`
  without labels or identifiers and `import-seg --segment-number`.
  Verify sparse, interleaved, odd-sized frames and overlapping masks
  with an independent Rust reader. Reject ambiguous requests and invalid
  references even in unselected segments.

- [x] Generate a [classic CT](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.2.html)
  file set with DICOMDIR using `ct fake --dicom DIR`. Use only the seeded
  phantom, create fresh UIDs and carry the [Synthetic Data flag](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.12.html)
  into derived SEG. Verify the index, pixel encoding and references with
  an independent Rust reader and the complete CLI workflow.

- [x] Support opt-in [recursive discovery](https://slicer.readthedocs.io/en/latest/user_guide/modules/dicom.html)
  and direct DICOMDIR input for series listing, CT import and SEG.
  Follow the [directory record links](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_F.3.2.2.html)
  and validate [File IDs](https://dicom.nema.org/medical/dicom/current/output/chtml/part10/sect_8.2.html),
  referenced objects and transfer syntaxes. Test nested, shuffled and
  missing files, invalid references, directory links and traversal limits.

- [x] Add `ct series` for mixed DICOM directories. Group CT instances by
  [Series Instance UID](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.7.3.html)
  without printing identifiers or filenames. Select a series for import
  and SEG by unique Series Number or a known member file. Keep unfiltered
  conversion strict. Test ambiguous numbers and missing members.

- [x] Add `ct uncrop-mask` using the original bounding mask and margin.
  Verify both coded transforms and reject mismatched crops before writing.
  Add `ct compare` with JSON and difference output. Test edited crops,
  empty masks, clipped margins and SEG round trips. Check all 65,536
  pairs of binary 2 × 2 × 2 masks against independent bit operations.

- [x] Add `ct locate` for mask bounds and centroid, including RAS millimetres
  when calibrated. Add `ct crop` with a clipped voxel margin. Verify both
  [NIfTI transforms](https://github.com/NIFTI-Imaging/nifti_clib/blob/master/niftilib/nifti1.h)
  independently, including reflected axes, shear and nonzero origins.

- [x] Add inclusive `threshold --upper` and `ct islands` for selecting
  the largest region, a seeded region or all regions of a minimum size.
  Preserve geometry and test six-neighbour connectivity, ties, invalid
  seeds, empty outputs and integration with measurement and SEG. Check
  all 256 binary 2 × 2 × 2 masks and the seeded phantom example.

- [x] P2. Add implicit VR, classic and [Enhanced CT](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_A.38.html),
  shared and per-frame transforms, RLE Lossless and JPEG Lossless Process 14.
  [dicom-pixeldata](https://docs.rs/dicom-pixeldata/latest/dicom_pixeldata/)
  offers broader codec support. It was unavailable in the offline build.
  This version uses `jpeg-decoder` with a bounded Part 10 reader and
  [DICOM RLE](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_G.html)
  decoder. Require one fragment per RLE frame and reject unsupported syntaxes.
- [x] P2. Add isotropic RAS+ resampling with linear interpolation for CT
  and nearest neighbour for labels. Compare oblique, tilted, anisotropic
  data with an analytic ramp and test reflected axes and singular transforms.
- [x] P3. Define the [metadata policy](spec/index.md#dicom-seg-metadata-policy)
  and export one [binary segment](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.20.2.html)
  with [source references](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_A.51.5.html).
  Retain original frame numbers after sorting. Reject masks on other grids.
- [x] Exercise eight classic and Enhanced CT input combinations, including
  per-frame scaling, and test malformed sequences and padding rejection in
  [the Rust suite](ct-cli/tests/interop.rs). Verify three classic series
  against known values and binary SEG packing across frame boundaries.
- [x] Trace the [small SEG readback discrepancy](spec/index.md#reader-compatibility)
  to the complete-byte loop in SimpleITK 2.6.0's default ITK 5.4.8
  dependency. [ITK 6639](https://github.com/InsightSoftwareConsortium/ITK/pull/6639)
  addresses the five trailing voxels. Preserve contiguous frame packing.
- [x] Check all 16 possible endings of the binary SEG pixel field against
  an independent reader. Confirm the foreground count and restored mask
  ignore all unused bits. Ship a [synthetic reader check](ct-cli/tests/fixtures/seg-45.zip)
  generated by `ct fake` and exercise the actual download in the CLI tests.
- [x] Replace the pending dcm2niix and pydicom comparisons in
  [CI](.github/workflows/ci.yml) with independent Rust checks for image
  geometry, intensity calibration, SEG pixel data and frame references.
- [x] Add classic and Enhanced JPEG Lossless fixtures split across fragments.
  Stream frames with empty or populated Basic Offset Tables. Validate
  Extended Offset Tables for single-fragment frames and reject malformed
  boundaries without creating output. Keep RLE to one fragment per frame.
- [x] Read a single binary SEG against the original CT series with
  `ct import-seg`. Verify references and geometry, map reordered or sparse
  frames to the source grid and test the final partial byte. Inspect masks
  with `ct window --mask` in all planes and preview a synthetic threshold
  overlay in the documentation viewer.
- [x] Add an [independent Rust corpus](ct-cli/tests/support/lossless.rs)
  with JPEG-LS restart markers, JPEG 2000 tiles and packet markers, and
  two-byte fragments. Check signed and unsigned 12–16 bit data and a
  512 × 512 slice covering every 16-bit pattern. Keep native codecs disabled.
- [ ] Check exported SEG in an independent viewer with the referenced
  images. Keep network archive access and diagnostic automation outside
  this local research toolkit.

## Implementation references

Use the DICOM [file format](https://dicom.nema.org/medical/dicom/current/output/chtml/part10/chapter_7.html),
[data element encoding](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_7.html),
[pixel representation](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_8.html),
[CT rescale rules](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.8.2.html)
and [image plane geometry](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.7.6.2.html).
Cross-check axis order and transforms against NiBabel's
[DICOM orientation](https://nipy.org/nibabel/dicom/dicom_orientation.html)
and [NIfTI affines](https://nipy.org/nibabel/nifti_images.html).
