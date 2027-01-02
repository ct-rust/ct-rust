use ct_core::{Error, Volume};
use std::ops::Range;

/// Storage axes, with the horizontal axis first and vertical axis second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    Xy,
    Xz,
    Yz,
}

impl Plane {
    /// Width, height, number of planes.
    pub fn dimensions(self, [x, y, z]: [usize; 3]) -> [usize; 3] {
        match self {
            Self::Xy => [x, y, z],
            Self::Xz => [x, z, y],
            Self::Yz => [y, z, x],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    Max,
    Min,
    Mean,
}

/// Project a nonempty, half-open range of planes before applying LINEAR
/// windowing. Returns one byte per pixel in row order without resampling.
pub fn window_slab(
    volume: &Volume,
    plane: Plane,
    range: Range<usize>,
    projection: Projection,
    center: f32,
    width: f32,
) -> Result<Vec<u8>, Error> {
    if !center.is_finite() || !width.is_finite() || width < 1. {
        return Err(Error::InvalidWindow);
    }
    let [w, h, depth] = plane.dimensions(volume.shape());
    if range.is_empty() || range.end > depth {
        return Err(Error::SliceOutOfBounds);
    }
    let [nx, ny, _] = volume.shape();
    let [du, dv, dk] = plane.dimensions([1, nx, nx * ny]);
    let mid = f64::from(center) - 0.5;
    let span = f64::from(width) - 1.;
    let mut pixels = Vec::with_capacity(w * h);
    for v in 0..h {
        for u in 0..w {
            let mut value = match projection {
                Projection::Max => f64::NEG_INFINITY,
                Projection::Min => f64::INFINITY,
                Projection::Mean => 0.,
            };
            for k in range.clone() {
                let sample = f64::from(volume.voxels()[u * du + v * dv + k * dk]);
                if !sample.is_finite() {
                    return Err(Error::NonFinite);
                }
                value = match projection {
                    Projection::Max => value.max(sample),
                    Projection::Min => value.min(sample),
                    Projection::Mean => value + sample,
                };
            }
            if projection == Projection::Mean {
                value /= range.len() as f64;
            }
            let pixel = if span == 0. {
                if value > mid { 255 } else { 0 }
            } else {
                (((value - mid) / span + 0.5).clamp(0., 1.) * 255.).round() as u8
            };
            pixels.push(pixel);
        }
    }
    Ok(pixels)
}

/// Render an RGB preview with an orange tint on the selected region.
/// Mask coverage is the union across the slab for every intensity projection.
pub fn window_overlay(
    volume: &Volume,
    mask: &Volume,
    plane: Plane,
    range: Range<usize>,
    projection: Projection,
    center: f32,
    width: f32,
) -> Result<Vec<u8>, Error> {
    if volume.shape() != mask.shape() || volume.geometry != mask.geometry {
        return Err(Error::GridMismatch);
    }
    if mask.voxels().iter().any(|&v| v != 0. && v != 1.) {
        return Err(Error::InvalidMask);
    }
    let gray = window_slab(volume, plane, range.clone(), projection, center, width)?;
    let coverage = window_slab(mask, plane, range, Projection::Max, 1., 1.)?;
    let mut rgb = Vec::with_capacity(gray.len() * 3);
    for (value, selected) in gray.into_iter().zip(coverage) {
        rgb.extend(if selected == 0 {
            [value; 3]
        } else {
            [255, 112, 48].map(|channel| value.midpoint(channel))
        });
    }
    Ok(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_uses_any_mask_hit_even_for_min_and_mean() {
        let v = Volume::new([2, 2, 2], vec![100.; 8]).unwrap();
        let mut mask = Volume::new([2, 2, 2], vec![0.; 8]).unwrap();
        mask.voxels_mut()[5] = 1.; // (1,0,1)
        let render = |mask: &Volume, plane, projection| {
            window_overlay(&v, mask, plane, 0..2, projection, 128., 256.)
        };
        for (plane, pixel) in [(Plane::Xy, 1), (Plane::Xz, 3), (Plane::Yz, 2)] {
            for mode in [Projection::Min, Projection::Mean, Projection::Max] {
                let mut expected = [100; 12];
                expected[pixel * 3..pixel * 3 + 3].copy_from_slice(&[177, 106, 74]);
                assert_eq!(render(&mask, plane, mode).unwrap(), expected);
            }
        }
        mask.voxels_mut()[0] = 0.5;
        assert_eq!(
            render(&mask, Plane::Xy, Projection::Max),
            Err(Error::InvalidMask)
        );
        mask.geometry.affine[0][3] = 10.;
        assert_eq!(
            render(&mask, Plane::Xy, Projection::Max),
            Err(Error::GridMismatch)
        );
    }

    #[test]
    fn axes_and_slabs() {
        let v = Volume::new([3, 2, 2], (0..12).map(|i| i as f32).collect()).unwrap();
        let render = |plane, r, p| window_slab(&v, plane, r, p, 128., 256.);
        assert_eq!(
            render(Plane::Xz, 1..2, Projection::Max).unwrap(),
            [3, 4, 5, 9, 10, 11]
        );
        assert_eq!(
            render(Plane::Yz, 0..3, Projection::Max).unwrap(),
            [2, 5, 8, 11]
        );
        assert_eq!(
            render(Plane::Yz, 1..3, Projection::Min).unwrap(),
            [1, 4, 7, 10]
        );
        assert_eq!(
            render(Plane::Xy, 0..2, Projection::Mean).unwrap(),
            [3, 4, 5, 6, 7, 8]
        );
        assert_eq!(
            render(Plane::Xz, 1..1, Projection::Min),
            Err(Error::SliceOutOfBounds)
        );
        assert_eq!(
            render(Plane::Xy, 0..3, Projection::Max),
            Err(Error::SliceOutOfBounds)
        );
    }
    #[test]
    fn project_before_clipping_and_reject_invalid_samples() {
        let mut v = Volume::new([1, 1, 2], vec![-100., 120.]).unwrap();
        assert_eq!(
            window_slab(&v, Plane::Xy, 0..2, Projection::Mean, 128., 256.).unwrap(),
            [10]
        );
        v.voxels_mut()[0] = f32::NAN;
        assert_eq!(
            window_slab(&v, Plane::Xy, 0..2, Projection::Max, 128., 256.),
            Err(Error::NonFinite)
        );
    }
}
