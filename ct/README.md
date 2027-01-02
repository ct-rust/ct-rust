# ct

CT volume tools with optional DICOM CT import, binary SEG reading and writing, NIfTI, processing, synthetic data and CLI features.

Enable `dicom` and `fake` together to create a synthetic DICOM study
with `ct::dicom::write_phantom("study", [128, 128, 41], 42)?`.
Read it back with `ct::dicom::read("study/DICOMDIR")?`.

The default build includes `dicom`, `nifti`, `process`, `fake`, and `cli`. Disable
defaults for the core volume type alone. Enable individual features for
library use. The CLI implementation also pulls in the DICOM, processing, phantom,
and NIfTI libraries.

```rust
fn main() -> ct::nifti::Result<()> {
    let mut v = ct::fake::phantom([64, 64, 32], 42)?;
    ct::process::normalize(&mut v)?;
    ct::nifti::write("scaled.nii.gz", &v)
}
```

See the [documentation](https://ct-rust.github.io/) for CLI examples.
