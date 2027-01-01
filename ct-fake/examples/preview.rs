//! Export raw simulated HU for the documentation viewer.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let v = ct_fake::phantom([128, 128, 41], 42)?;
    let bytes: Vec<u8> = v
        .voxels()
        .iter()
        .flat_map(|&v| (v as i16).to_le_bytes())
        .collect();
    std::fs::write("ct-rust.github.io/static/phantom.i16", bytes)?;
    Ok(())
}
