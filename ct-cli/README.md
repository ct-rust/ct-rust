# ct-cli

Command-line tools for CT volumes.

Run `ct` or `ct-cli` with no arguments for a three-command example using a
synthetic scan. Both print help and exit successfully. Use `ct help window`
or `ct window --help` for detailed usage. From the workspace, run
`cargo run -p ct-cli -- help window`.

`ct fake` and `ct-cli fake` show help and exit successfully without writing
files. Use `ct fake -o sample.nii.gz` to generate a volume. With `--seed` or
`--shape` alone the output defaults to `phantom.nii.gz`.

```sh
ct fake --seed 42 -o data.nii.gz
ct info data.nii.gz
ct info data.nii.gz --json
ct window data.nii.gz slab.png --plane yz --projection mean --slab 9
ct window data.nii.gz slice.png --slice 20 --center 40 --width 400
ct convert data.nii.gz data.nii
ct normalize data.nii scaled.nii
ct threshold scaled.nii mask.nii.gz --cutoff 0.5
ct measure data.nii.gz mask.nii.gz --json
ct window data.nii.gz overlay.png --mask mask.nii.gz
```

Use new output filenames. Existing files are never replaced.

## Generate a DICOM fixture

```sh
ct fake --dicom phantom --seed 42 --shape 128,128,41
ct series phantom/DICOMDIR --json
ct import phantom/DICOMDIR volume.nii.gz
```

`--dicom` creates a new directory and cannot be combined with `-o`.
Use `phantom/DICOMDIR` or `phantom/CT` as the source for SEG commands.
Keep that directory for the entire test. Each run uses new DICOM UIDs
even when the seed repeats.

## Filter a binary mask

```sh
ct threshold data.nii.gz band.nii.gz --cutoff 300 --upper 700
ct islands band.nii.gz largest.nii.gz --largest
ct islands band.nii.gz insert.nii.gz --seed 90,37,32
ct islands band.nii.gz filtered.nii.gz --min-size 100
```

Both intensity limits are inclusive. Omit `--upper` for a lower cutoff
alone. The seed above uses the default 128 × 128 × 64 phantom. Choose
one mode per command. Regions connect through voxel faces in 3D.

- `--largest` keeps one largest region. Ties favor the first voxel
  in storage order, with x varying fastest. An empty input fails.
- `--seed X,Y,Z` keeps the region containing a zero-based foreground voxel.
  Background seeds and coordinates outside the volume fail.
- `--min-size N` keeps regions with at least N voxels. This may leave
  an empty mask, which `measure` and `seg` reject.

## Locate and crop a mask

```sh
ct locate insert.nii.gz --json
ct crop data.nii.gz insert.nii.gz detail.nii.gz --margin 4
ct crop insert.nii.gz insert.nii.gz detail-mask.nii.gz --margin 4
ct measure detail.nii.gz detail-mask.nii.gz --json
```

`locate` reports the foreground count, inclusive voxel bounds and the
centroid in zero-based x, y, z order. The centroid can lie outside the
mask. `centroid_ras_mm` is null without usable spatial calibration.

`crop` copies a rectangular box, including background samples. The
optional margin adds up to that many voxels per face. Repeat the same
margin when cropping the mask. Use the full-size mask for SEG export.

## Restore and compare a cropped mask

```sh
ct threshold detail.nii.gz edited.nii.gz --cutoff 450
ct uncrop-mask edited.nii.gz insert.nii.gz full.nii.gz --margin 4
ct compare insert.nii.gz full.nii.gz --difference changes.nii.gz --json
ct window data.nii.gz changes.png --mask changes.nii.gz
```

Supply the original nonempty bounding mask and the same margin to
`uncrop-mask`. The edited mask must still match the cropped grid. The
result is zero outside the box. Matching geometry alone cannot establish
the source of the mask.

`compare REFERENCE CANDIDATE` reports their intersection, union, the
count unique to each mask, total differing voxels, Dice and Jaccard.
`--difference` writes a binary mask of the changes. A successful comparison
exits 0 even when the masks differ. Check `difference` for exact agreement.
With two empty masks it is zero and both overlap scores are null in JSON.

## Choose a DICOM series

```sh
ct series study/ --json
ct import study/ selected.nii.gz --series-number 7
```

Replace 7 with a number marked `unique_number: true`. If a number is missing
or repeated, use `--series-from study/member.dcm` with a known member of
the desired CT series. Use the same selector with `seg` and `import-seg`.
For a single dedicated CT series you can omit both flags.

The listing reports the CT type, file count and shape in columns, rows
and frames without decoding pixels. Directory reads are shallow by
default. Add `-r` or `--recursive` to `series`, `import`, `seg` and
`import-seg` for nested folders of DICOM files. Keep non-DICOM files
and outputs outside the scanned tree.

For indexed media, pass the index explicitly. The reader follows its CT
references, so unrelated files elsewhere on the medium are ignored.

```sh
ct series media/DICOMDIR --json
ct import media/DICOMDIR selected.nii.gz --series-number 7
```

## Inspect and export

`info --json` reports shape, spacing, spatial units, voxel count, minimum,
maximum and mean. Shape and spacing follow x, y, z order. Unknown units
are null. `info`, `locate`, `compare` and `measure` write JSON to stdout when requested.
Errors go to stderr. Argument errors exit with status 2 and failures while
processing a file exit with status 1.

Use `ct import series/ volume.nii.gz` for one supported classic or Enhanced CT series.
Read the [format limits](https://github.com/ct-rust/ct-rust/tree/main/ct-dicom)
before importing. Each plane uses storage axes. The `--slice` index is the
first slice in the slab. Run `ct window --help` for the available projections.
With `--mask`, a pixel is tinted orange when any slice in the slab has a
selected voxel there. Supply a binary mask on the same grid.

```sh
ct threshold volume.nii.gz region.nii.gz --cutoff 300
ct seg series/ region.nii.gz region.dcm --algorithm "ct threshold"
ct import-seg series/ region.dcm restored.nii.gz
ct compare region.nii.gz restored.nii.gz --json
ct window volume.nii.gz check.png --mask restored.nii.gz
ct resample volume.nii.gz aligned.nii.gz --spacing 1
ct resample region.nii.gz labels.nii.gz --spacing 1 --labels
```

SEG needs the original series and a matching binary mask. Verify provenance
before export. The SEG retains source identifiers. `import-seg` checks
those references and geometry to restore one binary segment. Keep the
SEG outside the source directory. Resampling aligns to
RAS+ in millimetres. Use `--labels` for nearest-neighbour interpolation and
`--fill` to set the value outside the image.

## Work with multiple binary segments

```sh
ct seg series/ mask.nii.gz both.dcm --add-mask second.nii.gz --algorithm manual
ct segments both.dcm --json
ct import-seg series/ both.dcm selected.nii.gz --segment-number 2
```

Repeat `--add-mask` for each extra mask on the source grid. They must
share the algorithm designation. Overlap is preserved. `segments` lists
segment numbers, encoded frame counts and foreground voxel counts without
printing labels or UIDs. Use `--segment-number` for the mask and, when
needed, `--series-number` for the source CT series.
