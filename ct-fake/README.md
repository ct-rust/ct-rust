# ct-fake

Reproducible synthetic CT phantoms.

`ct_fake::phantom([128, 128, 41], 42)` creates a deterministic volume with
a cylindrical shell, eight inserts, line pairs, and seeded noise of ±8 simulated HU. It uses no patient data.
The corresponding command is `ct fake --shape 128,128,41 --seed 42`.
Run `ct fake` to see output and size options without creating a file.

For a DICOM test fixture, use `ct fake --dicom study --shape 128,128,41 --seed 42`
or enable the `fake` feature of [ct-dicom](../ct-dicom/) and call
`ct_dicom::write_phantom("study", [128, 128, 41], 42)?`. The shape and seed
reproduce the pixels. Each export gets fresh identifiers and a timestamp.
