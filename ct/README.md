# ct

CT volume tools with optional DICOM import and SEG export, NIfTI, processing, synthetic data and CLI features.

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
