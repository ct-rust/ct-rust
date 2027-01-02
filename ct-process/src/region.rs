//! Locate a binary mask and extract a rectangular region on the same grid.
use crate::geometry::{inverse, map_point, shifted, transform};
use ct_core::{Error, Volume, voxel_count};
use std::array::from_fn;
use std::ops::Range;

/// Extent and unweighted centre of all foreground voxels, in x, y, z order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    pub count: usize,
    /// Inclusive, zero-based lower corner in storage axes.
    pub min_voxel: [usize; 3],
    /// Inclusive, zero-based upper corner in storage axes.
    pub max_voxel: [usize; 3],
    /// Mean voxel indices. The centroid can lie outside a nonconvex mask.
    pub centroid_voxel: [f64; 3],
    /// Coded RAS+ world coordinates, if the transform and units are usable.
    pub centroid_ras_mm: Option<[f64; 3]>,
}

/// Locate a nonempty binary mask. A coded sform takes precedence over qform.
/// Voxel coordinates are available even without spatial calibration.
pub fn locate(mask: &Volume) -> Result<Region, Error> {
    let [width, height, _] = mask.shape();
    let mut min_voxel = mask.shape();
    let mut max_voxel = [0; 3];
    let mut sums = [0_u64; 3];
    let mut count = 0;
    for (i, &value) in mask.voxels().iter().enumerate() {
        if value == 0. {
            continue;
        }
        if value != 1. {
            return Err(Error::InvalidMask);
        }
        count += 1;
        let point = [i % width, i / width % height, i / (width * height)];
        for axis in 0..3 {
            let x = point[axis];
            min_voxel[axis] = min_voxel[axis].min(x);
            max_voxel[axis] = max_voxel[axis].max(x);
            sums[axis] += x as u64;
        }
    }
    if count == 0 {
        return Err(Error::EmptyMask);
    }
    let centroid_voxel = sums.map(|sum| sum as f64 / count as f64);
    let centroid_ras_mm = transform(&mask.geometry).ok().and_then(|(rows, _)| {
        inverse(rows).ok()?;
        Some(map_point(rows, centroid_voxel))
    });
    Ok(Region {
        count,
        min_voxel,
        max_voxel,
        centroid_voxel,
        centroid_ras_mm,
    })
}

// Use identical clipping and row order when extracting and restoring a crop.
struct CropBox {
    start: [usize; 3],
    size: [usize; 3],
    full: [usize; 3],
}

impl CropBox {
    fn new(mask: &Volume, margin: usize) -> Result<Self, Error> {
        let region = locate(mask)?;
        let full = mask.shape();
        let start = region.min_voxel.map(|i| i.saturating_sub(margin));
        let size = from_fn(|axis| {
            (region.max_voxel[axis] + 1)
                .saturating_add(margin)
                .min(full[axis])
                - start[axis]
        });
        Ok(Self { start, size, full })
    }

    fn rows(&self) -> impl Iterator<Item = Range<usize>> {
        let [w, h, _] = self.full;
        let [x, y, z] = self.start;
        let [nx, ny, nz] = self.size;
        (z..z + nz).flat_map(move |k| {
            (y..y + ny).map(move |j| {
                let row = x + w * (j + h * k);
                row..row + nx
            })
        })
    }
}

/// Copy the bounding box of a nonempty binary mask, including background
/// samples inside the box. Grow each face by up to `margin` voxels without
/// extending outside the input. Coded sform and qform origins shift independently.
/// Pass the same mask as both arguments to crop the label map itself.
pub fn crop(image: &Volume, mask: &Volume, margin: usize) -> Result<Volume, Error> {
    if image.shape() != mask.shape() || image.geometry != mask.geometry {
        return Err(Error::GridMismatch);
    }
    let bounds = CropBox::new(mask, margin)?;
    let geometry = shifted(&image.geometry, bounds.start)?;
    let mut values = Vec::with_capacity(voxel_count(bounds.size)?);
    for row in bounds.rows() {
        values.extend_from_slice(&image.voxels()[row]);
    }
    let mut output = Volume::new(bounds.size, values)?;
    output.geometry = geometry;
    Ok(output)
}

/// Place a possibly edited binary crop back on the full grid in place.
/// Supply the original nonempty bounding mask and the margin used by [crop].
/// The result is zero outside the box. A fully cleared crop is valid.
/// Errors leave the original unchanged. Check provenance separately, especially
/// on uncoded grids where the crop has no recorded world position.
pub fn uncrop_mask(original: &mut Volume, cropped: &Volume, margin: usize) -> Result<(), Error> {
    let bounds = CropBox::new(original, margin)?;
    if cropped.shape() != bounds.size
        || cropped.geometry != shifted(&original.geometry, bounds.start)?
    {
        return Err(Error::CropMismatch);
    }
    if cropped.voxels().iter().any(|&v| v != 0. && v != 1.) {
        return Err(Error::InvalidMask);
    }
    // The box contains every original foreground voxel by construction.
    for (row, values) in bounds
        .rows()
        .zip(cropped.voxels().chunks_exact(bounds.size[0]))
    {
        original.voxels_mut()[row].copy_from_slice(values);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_qform_and_reflected_slice_axis_in_micrometres() {
        let mut mask = Volume::new([4, 3, 4], vec![0.; 48]).unwrap();
        mask.voxels_mut()[17] = 1.; // 1,1,1
        mask.voxels_mut()[34] = 1.; // 2,2,2
        let g = &mut mask.geometry;
        g.units = 3;
        g.sform_code = 0;
        g.qform_code = 1;
        g.quaternion = [0., 0., 1.]; // half-turn around z
        g.qfac = -1.;
        g.spacing = [2000., 3000., 4000.];
        g.offset = [10000., 20000., 30000.];
        let region = locate(&mask).unwrap();
        assert_eq!(region.centroid_voxel, [1.5; 3]);
        assert_eq!(region.centroid_ras_mm, Some([7., 15.5, 24.]));
        let part = crop(&mask, &mask, 0).unwrap();
        assert_eq!(part.geometry.offset, [8000., 17000., 26000.]);
        assert_eq!(part.geometry.affine, mask.geometry.affine);
        assert_eq!(
            locate(&part).unwrap().centroid_ras_mm,
            region.centroid_ras_mm
        );
    }

    #[test]
    fn margin_clips_each_face_and_preserves_background_samples() {
        let image = Volume::new([5, 4, 3], (0..60).map(|v| v as f32).collect()).unwrap();
        let mut mask = image.clone();
        mask.voxels_mut().fill(0.);
        mask.voxels_mut()[14] = 1.; // 4,2,0
        let part = crop(&image, &mask, 1).unwrap();
        assert_eq!(part.shape(), [2, 3, 2]);
        assert_eq!(
            part.voxels(),
            &[8., 9., 13., 14., 18., 19., 28., 29., 33., 34., 38., 39.]
        );
        assert_eq!(part.geometry.affine.map(|r| r[3]), [3., 1., 0.]);
        assert!(crop(&image, &mask, usize::MAX).unwrap() == image);
        let single = crop(&image, &mask, 0).unwrap();
        assert_eq!(single.shape(), [1; 3]);
        assert_eq!(single.voxels(), &[14.]);
    }

    #[test]
    fn restore_edited_box_including_clipped_margins() {
        let mut mask = Volume::new([5, 4, 3], vec![0.; 60]).unwrap();
        mask.voxels_mut()[14] = 1.;
        let mut part = crop(&mask, &mask, 1).unwrap();
        part.voxels_mut().fill(0.);
        part.voxels_mut()[0] = 1.;
        part.voxels_mut()[11] = 1.;
        let mut result = mask.clone();
        uncrop_mask(&mut result, &part, 1).unwrap();
        assert_eq!(result.geometry, mask.geometry);
        for (i, &v) in result.voxels().iter().enumerate() {
            assert_eq!(v, f32::from(i == 8 || i == 39));
        }
        part.voxels_mut().fill(0.);
        uncrop_mask(&mut mask, &part, 1).unwrap();
        assert!(mask.voxels().iter().all(|&v| v == 0.));
        assert_eq!(uncrop_mask(&mut mask, &part, 1), Err(Error::EmptyMask));
    }

    #[test]
    fn restore_validates_the_entire_grid_before_writing() {
        let mut full = Volume::new([7, 5, 3], vec![0.; 105]).unwrap();
        full.voxels_mut()[52] = 1.;
        full.geometry.qform_code = 1;
        full.geometry.qfac = -1.;
        full.geometry.affine[0][1] = 0.5;
        let original = full.clone();
        let mut part = crop(&full, &full, 1).unwrap();
        assert_eq!(uncrop_mask(&mut full, &part, 0), Err(Error::CropMismatch));
        part.geometry.offset[0] += 1.;
        assert_eq!(uncrop_mask(&mut full, &part, 1), Err(Error::CropMismatch));
        part.geometry.offset[0] -= 1.;
        part.geometry.affine[1][3] += 1.;
        assert_eq!(uncrop_mask(&mut full, &part, 1), Err(Error::CropMismatch));
        part.geometry.affine[1][3] -= 1.;
        part.voxels_mut().fill(1.);
        part.voxels_mut()[26] = 0.5;
        assert_eq!(uncrop_mask(&mut full, &part, 1), Err(Error::InvalidMask));
        assert!(full == original);
    }

    #[test]
    fn uncoded_unknown_and_invalid_transforms() {
        let mut mask = Volume::new([2, 1, 1], vec![0., 1.]).unwrap();
        mask.geometry.sform_code = 0;
        assert_eq!(locate(&mask).unwrap().centroid_ras_mm, None);
        assert_eq!(crop(&mask, &mask, 0).unwrap().geometry, mask.geometry);
        mask.geometry.sform_code = 1;
        mask.geometry.units = 0;
        assert_eq!(locate(&mask).unwrap().centroid_ras_mm, None);
        assert_eq!(crop(&mask, &mask, 0).unwrap().geometry.affine[0][3], 1.);
        mask.geometry.units = 1;
        assert_eq!(
            locate(&mask).unwrap().centroid_ras_mm,
            Some([1000., 0., 0.])
        );
        mask.geometry.qform_code = 2;
        mask.geometry.qfac = 2.;
        // A valid sform supplies the centroid, but a crop must update both forms.
        assert_eq!(
            locate(&mask).unwrap().centroid_ras_mm,
            Some([1000., 0., 0.])
        );
        assert_eq!(crop(&mask, &mask, 0).err(), Some(Error::InvalidGeometry));
        mask.geometry.qfac = 1.;
        mask.geometry.affine[0] = [0.; 4];
        assert_eq!(locate(&mask).unwrap().centroid_ras_mm, None);
        assert_eq!(crop(&mask, &mask, 0).err(), Some(Error::InvalidGeometry));
        mask.geometry.affine[0] = [f32::MAX, 0., 0., f32::MAX];
        assert_eq!(crop(&mask, &mask, 0).err(), Some(Error::InvalidGeometry));
    }

    #[test]
    fn invalid_masks_and_different_grids() {
        let image = Volume::new([2, 1, 1], vec![1., 1.]).unwrap();
        let mut mask = image.clone();
        for invalid in [0.5, 2., -1., f32::INFINITY, f32::NAN] {
            mask.voxels_mut()[1] = invalid;
            assert_eq!(locate(&mask), Err(Error::InvalidMask));
            assert_eq!(crop(&image, &mask, 0).err(), Some(Error::InvalidMask));
        }
        mask.voxels_mut().fill(0.);
        assert_eq!(locate(&mask), Err(Error::EmptyMask));
        assert_eq!(crop(&image, &mask, 0).err(), Some(Error::EmptyMask));
        mask.geometry.affine[0][3] += 1.;
        assert_eq!(crop(&image, &mask, 0).err(), Some(Error::GridMismatch));
    }
}
