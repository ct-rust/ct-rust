//! Deterministic CT test data. All regions are geometric and synthetic.
use ct_core::{Error, Volume, voxel_count};

/// Build a cylindrical phantom with a dense shell, eight inserts and line pairs.
/// Intensities are simulated Hounsfield units (HU) with integer noise of ±8.
/// The inserts taper towards the ends of the cylinder. Spacing is 1 mm.
///
/// ```
/// let image = ct_fake::phantom([128, 128, 41], 42)?;
/// assert!(image.get([0, 0, 0]).unwrap() < -990.);
/// # Ok::<(), ct_core::Error>(())
/// ```
pub fn phantom(shape: [usize; 3], seed: u64) -> Result<Volume, Error> {
    let mut values = Vec::with_capacity(voxel_count(shape)?);
    let [width, height, depth] = shape;
    let coordinate = |i: usize, n: usize| (2. * i as f32 + 1.) / n as f32 - 1.;
    let mut state = seed;
    for k in 0..depth {
        let z = coordinate(k, depth);
        for j in 0..height {
            let y = coordinate(j, height);
            for i in 0..width {
                let x = coordinate(i, width);
                // Fixed LCG for stable fixtures across platforms and dependency updates.
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let noise = ((state >> 32) % 17) as f32 - 8.;
                values.push(material(x, y, z) + noise);
            }
        }
    }
    Volume::new(shape, values)
}

fn material(x: f32, y: f32, z: f32) -> f32 {
    let r2 = x * x + y * y;
    if r2 > 0.94 * 0.94 {
        return -1000.;
    }
    if r2 > 0.895 * 0.895 {
        return 760.;
    }
    if r2 > 0.86 * 0.86 {
        return -100.;
    }
    for (cx, cy, hu) in [
        (0., -0.58, 1050.),
        (0.41, -0.41, 450.),
        (0.58, 0., 160.),
        (0.41, 0.41, 60.),
        (0., 0.58, -100.),
        (-0.41, 0.41, -300.),
        (-0.58, 0., -700.),
        (-0.41, -0.41, -980.),
    ] {
        if (x - cx).powi(2) + (y - cy).powi(2) < 0.16 * 0.16 * (1. - z * z) {
            return hu;
        }
    }
    if x.abs() < 0.23 && y.abs() < 0.21 && z.abs() < 0.65 {
        let pitch = if y < -0.07 {
            0.12
        } else if y < 0.07 {
            0.08
        } else {
            0.05
        };
        if (x + 0.24) % pitch < pitch * 0.5 {
            return 320.;
        }
    }
    0.
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeded_inserts() {
        let a = phantom([101, 101, 5], 0).unwrap();
        assert!(a == phantom([101, 101, 5], 0).unwrap());
        assert!(a != phantom([101, 101, 5], 1).unwrap());
        for (at, hu) in [
            ([0, 0, 2], -1000.),
            ([50, 21, 2], 1050.),
            ([21, 50, 2], -700.),
            ([50, 50, 0], 0.),
        ] {
            assert!((a.get(at).unwrap() - hu).abs() <= 8.);
        }
        assert!(phantom([usize::MAX; 3], 0).is_err());
    }
}
