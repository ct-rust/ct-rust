//! Intensity statistics, normalization and masking for CT volumes.
use ct_core::{Error, Volume};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    pub min: f32,
    pub max: f32,
    pub mean: f64,
}

/// Reject nonfinite data before any in-place operation.
pub fn stats(volume: &Volume) -> Result<Stats, Error> {
    let (mut min, mut max, mut sum) = (f32::INFINITY, f32::NEG_INFINITY, 0_f64);
    for &value in volume.voxels() {
        if !value.is_finite() {
            return Err(Error::NonFinite);
        }
        min = min.min(value);
        max = max.max(value);
        sum += f64::from(value);
    }
    Ok(Stats {
        min,
        max,
        mean: sum / volume.voxels().len() as f64,
    })
}

/// Linearly scale to [0, 1]. Constant images become all zeros.
pub fn normalize(volume: &mut Volume) -> Result<(), Error> {
    let Stats { min, max, .. } = stats(volume)?;
    let range = f64::from(max) - f64::from(min);
    if range == 0. {
        volume.voxels_mut().fill(0.);
    } else {
        for value in volume.voxels_mut() {
            *value = ((f64::from(*value) - f64::from(min)) / range) as f32;
        }
    }
    Ok(())
}

/// Set values at or above the cutoff to one, all others to zero.
pub fn threshold(volume: &mut Volume, cutoff: f32) -> Result<(), Error> {
    threshold_range(volume, cutoff, f32::MAX)
}

/// Select finite intensities in the inclusive interval `[lower, upper]`.
/// Invalid bounds or nonfinite samples leave the volume unchanged.
pub fn threshold_range(volume: &mut Volume, lower: f32, upper: f32) -> Result<(), Error> {
    if !lower.is_finite() || !upper.is_finite() {
        return Err(Error::NonFinite);
    }
    if upper < lower {
        return Err(Error::InvalidThresholdRange);
    }
    if !volume.voxels().iter().all(|v| v.is_finite()) {
        return Err(Error::NonFinite);
    }
    for value in volume.voxels_mut() {
        *value = if (lower..=upper).contains(value) {
            1.
        } else {
            0.
        };
    }
    Ok(())
}

/// Map one zero-based x-y slice to 8-bit grayscale using the DICOM LINEAR
/// window function (PS3.3 C.11.2.1.2.1). Center and width use the same
/// units as the input. This leaves the source intensities unchanged.
pub fn window(volume: &Volume, z: usize, center: f32, width: f32) -> Result<Vec<u8>, Error> {
    window_slab(
        volume,
        Plane::Xy,
        z..z.saturating_add(1),
        Projection::Max,
        center,
        width,
    )
}

mod view;
pub use view::{Plane, Projection, window_overlay, window_slab};
mod measure;
pub use measure::{Measurement, measure};
mod compare;
pub use compare::{MaskComparison, compare_and_diff, compare_masks};
mod islands;
pub use islands::{IslandSelection, filter_islands};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_limits_and_slice_order() {
        let v = Volume::new([4, 1, 2], vec![-1000., -1., 0., 1000., 0., 1., 128., 255.]).unwrap();
        assert_eq!(window(&v, 0, 0., 1.).unwrap(), [0, 0, 255, 255]);
        assert_eq!(window(&v, 1, 128., 256.).unwrap(), [0, 1, 128, 255]);
        assert_eq!(window(&v, usize::MAX, 0., 1.), Err(Error::SliceOutOfBounds));
        for width in [0., 0.99, f32::NAN, f32::INFINITY] {
            assert_eq!(window(&v, 0, 10., width), Err(Error::InvalidWindow));
        }
        assert_eq!(v.get([0, 0, 0]), Some(-1000.));
    }

    #[test]
    fn extremes_and_constant() {
        let mut v = Volume::new([3, 1, 1], vec![f32::MIN, 0., f32::MAX]).unwrap();
        normalize(&mut v).unwrap();
        assert_eq!(v.voxels(), &[0., 0.5, 1.]);
        assert_eq!(stats(&v).unwrap().mean, 0.5);
        threshold(&mut v, 0.5).unwrap();
        assert_eq!(v.voxels(), &[0., 1., 1.]);
        v.voxels_mut().fill(12.);
        normalize(&mut v).unwrap();
        assert_eq!(v.voxels(), &[0.; 3]);
    }

    #[test]
    fn inclusive_range_validates_before_writing() {
        let mut image = Volume::new([5, 1, 1], vec![-3., -2., -1., 0., 1.]).unwrap();
        for (low, high, error) in [
            (0., -1., Error::InvalidThresholdRange),
            (0., f32::INFINITY, Error::NonFinite),
            (f32::NAN, 2., Error::NonFinite),
        ] {
            assert_eq!(threshold_range(&mut image, low, high), Err(error));
            assert_eq!(image.voxels(), &[-3., -2., -1., 0., 1.]);
        }
        let mut exact = image.clone();
        threshold_range(&mut exact, -1., -1.).unwrap();
        assert_eq!(exact.voxels(), &[0., 0., 1., 0., 0.]);
        threshold_range(&mut image, -2., 0.).unwrap();
        assert_eq!(image.voxels(), &[0., 1., 1., 1., 0.]);
    }

    #[test]
    fn invalid_data_is_never_partially_changed() {
        let mut v = Volume::new([2, 1, 1], vec![3., f32::INFINITY]).unwrap();
        assert_eq!(normalize(&mut v), Err(Error::NonFinite));
        assert_eq!(threshold(&mut v, 1.), Err(Error::NonFinite));
        assert_eq!(v.voxels()[0], 3.);
    }
}

mod resample;
pub use resample::{Interpolation, resample_ras};
mod geometry;
mod region;
pub use region::{Region, crop, locate, uncrop_mask};
