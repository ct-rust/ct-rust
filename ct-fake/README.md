# ct-fake

Reproducible synthetic CT phantoms.

`ct_fake::phantom([128, 128, 41], 42)` creates a deterministic volume with
a cylindrical shell, eight inserts, line pairs, and seeded noise of ±8 simulated HU. It uses no patient data.
The corresponding command is `ct fake --shape 128,128,41 --seed 42`.
Run `ct fake --help` to see output and size options.
