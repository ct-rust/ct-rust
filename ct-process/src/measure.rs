use ct_core::{Error, Geometry, Volume};

/// Summary of the selected voxels in input intensity units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measurement {
    pub count: usize,
    /// None for unknown spatial units or invalid calibration.
    pub volume_mm3: Option<f64>,
    pub min: f32,
    pub max: f32,
    pub mean: f64,
    /// Sample standard deviation, undefined for a single voxel.
    pub sample_stddev: Option<f64>,
}

fn voxel_mm3(g: &Geometry) -> Option<f64> {
    let scale: f64 = match g.units {
        1 => 1000.,
        2 => 1.,
        3 => 0.001,
        _ => return None,
    };
    let size = if g.sform_code > 0 {
        // Absolute determinant handles flips, rotations and shear.
        let [[a, b, c, _], [d, e, f, _], [h, i, j, _]] = g.affine.map(|row| row.map(f64::from));
        (a * (e * j - f * i) - b * (d * j - f * h) + c * (d * i - e * h)).abs()
    } else {
        if g.spacing.iter().any(|&s| s <= 0.) {
            return None;
        }
        g.spacing.into_iter().map(f64::from).product()
    };
    (size.is_finite() && size > 0.).then_some(size * scale.powi(3))
}

/// Measure a binary mask on an identical grid. Only selected samples
/// contribute. No alignment, interpolation or intensity conversion is done.
pub fn measure(image: &Volume, mask: &Volume) -> Result<Measurement, Error> {
    if image.shape() != mask.shape() || image.geometry != mask.geometry {
        return Err(Error::GridMismatch);
    }
    let (mut count, mut mean, mut m2) = (0usize, 0_f64, 0_f64);
    let (mut min, mut max) = (f32::INFINITY, f32::NEG_INFINITY);
    for (&sample, &label) in image.voxels().iter().zip(mask.voxels()) {
        if label == 0. {
            continue;
        }
        if label != 1. {
            return Err(Error::InvalidMask);
        }
        if !sample.is_finite() {
            return Err(Error::NonFinite);
        }
        min = min.min(sample);
        max = max.max(sample);
        count += 1;
        // Welford's algorithm avoids subtracting two large sums of squares.
        let delta = f64::from(sample) - mean;
        mean += delta / count as f64;
        m2 += delta * (f64::from(sample) - mean);
    }
    if count == 0 {
        return Err(Error::EmptyMask);
    }
    Ok(Measurement {
        count,
        volume_mm3: voxel_mm3(&image.geometry).map(|v| v * count as f64),
        min,
        max,
        mean,
        sample_stddev: (count > 1).then(|| (m2 / (count - 1) as f64).sqrt()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_samples_and_sheared_grid() {
        let mut image = Volume::new([4, 1, 1], vec![1., f32::NAN, 3., 5.]).unwrap();
        image.geometry.affine = [[-2., 1., 0., 5.], [0., 3., 1., 0.], [0., 0., 4., 0.]];
        let mut mask = image.clone();
        mask.voxels_mut().copy_from_slice(&[1., 0., 1., 1.]);
        assert_eq!(
            measure(&image, &mask).unwrap(),
            Measurement {
                count: 3,
                volume_mm3: Some(72.),
                min: 1.,
                max: 5.,
                mean: 3.,
                sample_stddev: Some(2.)
            }
        );
        mask.voxels_mut()[1] = 1.;
        assert_eq!(measure(&image, &mask), Err(Error::NonFinite));
        mask.voxels_mut()[1] = 0.5;
        assert_eq!(measure(&image, &mask), Err(Error::InvalidMask));
        mask.voxels_mut().fill(0.);
        assert_eq!(measure(&image, &mask), Err(Error::EmptyMask));
        mask.geometry.affine[0][3] += 1.;
        assert_eq!(measure(&image, &mask), Err(Error::GridMismatch));
    }
    #[test]
    fn singleton_and_units() {
        let mut v = Volume::new([1; 3], vec![1.]).unwrap();
        v.geometry.sform_code = 0;
        v.geometry.units = 3;
        v.geometry.spacing = [1000., 2000., 3000.];
        let m = measure(&v, &v).unwrap();
        assert_eq!(m.sample_stddev, None);
        assert!((m.volume_mm3.unwrap() - 6.).abs() < 1e-10);
        v.geometry.units = 0;
        assert_eq!(measure(&v, &v).unwrap().volume_mm3, None);
    }
}
