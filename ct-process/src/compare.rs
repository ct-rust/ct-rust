//! Exact foreground overlap on a common voxel grid.
use ct_core::{Error, Volume};
use std::num::NonZeroUsize;

/// Disjoint foreground counts. Background shared by both masks is excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskComparison {
    pub intersection: usize,
    pub reference_only: usize,
    pub candidate_only: usize,
}

impl MaskComparison {
    /// Number of voxels for which the two masks disagree.
    pub fn difference(self) -> usize {
        self.reference_only + self.candidate_only
    }

    /// Number of voxels selected in either or both masks.
    pub fn union(self) -> usize {
        self.intersection + self.difference()
    }

    /// Twice the intersection divided by the sum of foreground counts.
    /// Undefined for two empty masks.
    pub fn dice(self) -> Option<f64> {
        let total = NonZeroUsize::new(self.union() + self.intersection)?;
        Some(2. * self.intersection as f64 / total.get() as f64)
    }

    /// Intersection divided by union. Undefined for two empty masks.
    pub fn jaccard(self) -> Option<f64> {
        let union = NonZeroUsize::new(self.union())?;
        Some(self.intersection as f64 / union.get() as f64)
    }
}

/// Compare two binary masks on identical grids without alignment or resampling.
pub fn compare_masks(reference: &Volume, candidate: &Volume) -> Result<MaskComparison, Error> {
    if reference.shape() != candidate.shape() || reference.geometry != candidate.geometry {
        return Err(Error::GridMismatch);
    }
    let mut counts = MaskComparison {
        intersection: 0,
        reference_only: 0,
        candidate_only: 0,
    };
    for (&a, &b) in reference.voxels().iter().zip(candidate.voxels()) {
        match (a, b) {
            (0., 0.) => {}
            (1., 1.) => counts.intersection += 1,
            (1., 0.) => counts.reference_only += 1,
            (0., 1.) => counts.candidate_only += 1,
            _ => return Err(Error::InvalidMask),
        }
    }
    Ok(counts)
}

/// Compare masks and replace the candidate with their binary symmetric
/// difference. The candidate is unchanged if validation fails.
pub fn compare_and_diff(
    reference: &Volume,
    candidate: &mut Volume,
) -> Result<MaskComparison, Error> {
    let counts = compare_masks(reference, candidate)?;
    for (&a, b) in reference.voxels().iter().zip(candidate.voxels_mut()) {
        *b = f32::from(a != *b);
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(bits: u8) -> Volume {
        Volume::new([2; 3], (0..8).map(|i| f32::from((bits >> i) & 1)).collect()).unwrap()
    }

    #[test]
    fn every_pair_of_binary_cubes_matches_bit_set_operations() {
        for a in 0..=255u8 {
            let reference = cube(a);
            for b in 0..=255u8 {
                let mut candidate = cube(b);
                let result = compare_and_diff(&reference, &mut candidate).unwrap();
                assert!(candidate == cube(a ^ b));
                assert_eq!(result.reference_only, (a & !b).count_ones() as usize);
                assert_eq!(result.candidate_only, (b & !a).count_ones() as usize);
                assert_eq!(result.difference(), (a ^ b).count_ones() as usize);
                assert_eq!(result.union(), (a | b).count_ones() as usize);
                let intersection = (a & b).count_ones();
                assert_eq!(result.intersection, intersection as usize);
                let total = a.count_ones() + b.count_ones();
                assert_eq!(
                    result.dice(),
                    (total != 0).then(|| f64::from(2 * intersection) / f64::from(total))
                );
                assert_eq!(
                    result.jaccard(),
                    (total != 0).then(|| f64::from(intersection) / f64::from((a | b).count_ones()))
                );
            }
        }
    }

    #[test]
    fn errors_leave_candidate_unchanged() {
        let mut reference = cube(255);
        let mut candidate = cube(37);
        let original = candidate.clone();
        reference.geometry.affine[0][3] = 1.;
        assert_eq!(
            compare_and_diff(&reference, &mut candidate),
            Err(Error::GridMismatch)
        );
        assert!(candidate == original);
        reference.geometry = candidate.geometry.clone();
        for invalid in [2., 0.5, -1., f32::NAN, f32::INFINITY] {
            reference.voxels_mut()[7] = invalid;
            assert_eq!(
                compare_and_diff(&reference, &mut candidate),
                Err(Error::InvalidMask)
            );
            assert!(candidate == original);
            assert_eq!(
                compare_masks(&candidate, &reference),
                Err(Error::InvalidMask)
            );
        }
    }
}
