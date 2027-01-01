# ct-cli

Command-line tools for CT volumes.

The `ct` wrapper and the standalone `ct-cli` binary both call
`ct_cli::run()`. Run `cargo run -p ct-cli -- fake --help` from the workspace.

```sh
ct fake --seed 42 -o data.nii.gz
ct info data.nii.gz
ct window data.nii.gz slab.png --plane yz --projection mean --slab 9
ct window data.nii.gz slice.png --slice 20 --center 40 --width 400
ct convert data.nii.gz data.nii
ct normalize data.nii scaled.nii
ct threshold scaled.nii mask.nii.gz --cutoff 0.5
ct measure data.nii.gz mask.nii.gz --json
```

Use new output filenames. Existing files are never replaced.

Use `ct import series/ volume.nii.gz` for one supported classic or Enhanced CT series.
Read the [format limits](https://github.com/ct-rust/ct-rust/tree/main/ct-dicom)
before importing. Each plane uses storage axes. The `--slice` index is the
first slice in the slab. Run `ct window --help` for the available projections.

```sh
ct threshold volume.nii.gz region.nii.gz --cutoff 300
ct seg series/ region.nii.gz region.dcm --algorithm "ct threshold"
ct resample volume.nii.gz aligned.nii.gz --spacing 1
ct resample region.nii.gz labels.nii.gz --spacing 1 --labels
```

SEG needs the original series and a matching binary mask. Verify provenance
before export. The output retains source identifiers. Resampling aligns to
RAS+ in millimetres. Use `--labels` for nearest-neighbour interpolation and
`--fill` to set the value outside the image.
