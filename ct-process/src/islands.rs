//! Face-connected components of a binary volume.
use ct_core::{Error, Volume};
use std::{collections::VecDeque, num::NonZeroUsize};

/// Which six-connected foreground regions to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandSelection {
    /// Keep one region. Ties go to the first voxel in x-fastest storage order.
    Largest,
    /// Keep the region containing a zero-based [x, y, z] foreground voxel.
    Seed([usize; 3]),
    /// Keep every region containing at least this many voxels.
    MinSize(NonZeroUsize),
}

/// Filter a binary mask in place, preserving shape and spatial metadata.
/// A shared face connects two voxels. Edge and corner contacts do not count.
/// Invalid masks or seeds leave the input unchanged. `Largest` needs a
/// nonempty mask. `MinSize` may return an empty mask.
pub fn filter_islands(mask: &mut Volume, selection: IslandSelection) -> Result<(), Error> {
    if mask.voxels().iter().any(|&v| v != 0. && v != 1.) {
        return Err(Error::InvalidMask);
    }
    let shape = mask.shape();
    let mut queue = VecDeque::new();
    // Use the mask itself for visit markers. No second label volume is needed.
    const VISITED: f32 = 2.;
    let keep = match selection {
        IslandSelection::Seed([x, y, z]) => {
            if mask.get([x, y, z]).ok_or(Error::SeedOutOfBounds)? == 0. {
                return Err(Error::SeedOnBackground);
            }
            let start = x + shape[0] * (y + shape[1] * z);
            flood(mask.voxels_mut(), shape, start, VISITED, &mut queue);
            VISITED
        }
        IslandSelection::Largest | IslandSelection::MinSize(_) => {
            let values = mask.voxels_mut();
            let mut largest = None;
            let mut best_size = 0;
            for i in 0..values.len() {
                if values[i] != 1. {
                    continue;
                }
                let size = flood(values, shape, i, VISITED, &mut queue);
                if let IslandSelection::MinSize(min) = selection {
                    if size < min.get() {
                        flood(values, shape, i, 0., &mut queue);
                    }
                } else if size > best_size {
                    largest = Some(i);
                    best_size = size;
                }
            }
            if selection == IslandSelection::Largest {
                let start = largest.ok_or(Error::EmptyMask)?;
                flood(values, shape, start, 1., &mut queue);
                1.
            } else {
                VISITED
            }
        }
    };
    for v in mask.voxels_mut() {
        *v = if *v == keep { 1. } else { 0. };
    }
    Ok(())
}

// Mark when queued so each voxel enters the frontier once per traversal.
// The volume limit guarantees that flat indices fit in u32.
fn flood(
    values: &mut [f32],
    [width, height, _]: [usize; 3],
    start: usize,
    mark: f32,
    queue: &mut VecDeque<u32>,
) -> usize {
    const { assert!(ct_core::MAX_VOXELS <= u32::MAX as usize) }
    let original = values[start];
    values[start] = mark;
    queue.push_back(start as u32);
    let plane = width * height;
    let len = values.len();
    let mut count = 0;
    while let Some(index) = queue.pop_front() {
        count += 1;
        let i = index as usize;
        let x = i % width;
        let y = i / width % height;
        let mut visit = |j: usize| {
            if values[j] == original {
                values[j] = mark;
                queue.push_back(j as u32);
            }
        };
        if x > 0 {
            visit(i - 1);
        }
        if x + 1 < width {
            visit(i + 1);
        }
        if y > 0 {
            visit(i - width);
        }
        if y + 1 < height {
            visit(i + width);
        }
        if i >= plane {
            visit(i - plane);
        }
        if i + plane < len {
            visit(i + plane);
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn min_size(n: usize) -> IslandSelection {
        IslandSelection::MinSize(NonZeroUsize::new(n).unwrap())
    }

    #[test]
    fn all_binary_cubes_match_coordinate_connectivity() {
        // For a 2x2x2 cube, flipping one coordinate bit crosses a face.
        // Compute the closure independently of the production strides.
        for bits in 0..=255_u8 {
            let values = (0..8).map(|i| f32::from((bits >> i) & 1)).collect();
            let input = Volume::new([2; 3], values).unwrap();
            let check = |mode, expected: u8| {
                let mut output = input.clone();
                filter_islands(&mut output, mode).unwrap();
                for (i, &v) in output.voxels().iter().enumerate() {
                    assert_eq!(
                        v,
                        f32::from((expected >> i) & 1),
                        "{bits:08b} {mode:?} voxel {i}"
                    );
                }
            };
            let mut largest = 0_u8;
            let mut pairs_or_larger = 0;
            for i in 0..8 {
                if bits & (1 << i) == 0 {
                    continue;
                }
                let mut region = 1_u8 << i;
                loop {
                    let before = region;
                    for j in 0..8 {
                        if region & (1 << j) != 0 {
                            for axis in [1, 2, 4] {
                                region |= bits & (1 << (j ^ axis));
                            }
                        }
                    }
                    if region == before {
                        break;
                    }
                }
                check(IslandSelection::Seed([i & 1, (i >> 1) & 1, i >> 2]), region);
                if region.count_ones() > largest.count_ones() {
                    largest = region;
                }
                if region.count_ones() >= 2 {
                    pairs_or_larger |= region;
                }
            }
            if bits != 0 {
                check(IslandSelection::Largest, largest);
            }
            check(min_size(2), pairs_or_larger);
            check(min_size(9), 0);
        }
    }

    #[test]
    fn validation_never_changes_the_mask() {
        let mut mask = Volume::new([3, 1, 1], vec![1., 0., 1.]).unwrap();
        for (seed, error) in [
            ([1, 0, 0], Error::SeedOnBackground),
            ([3, 0, 0], Error::SeedOutOfBounds),
            ([0, 1, 0], Error::SeedOutOfBounds),
            ([0, 0, usize::MAX], Error::SeedOutOfBounds),
        ] {
            assert_eq!(
                filter_islands(&mut mask, IslandSelection::Seed(seed)),
                Err(error)
            );
            assert_eq!(mask.voxels(), &[1., 0., 1.]);
        }
        for value in [2., -1., 0.5, f32::NAN] {
            mask.voxels_mut()[2] = value;
            assert_eq!(
                filter_islands(&mut mask, IslandSelection::Largest),
                Err(Error::InvalidMask)
            );
            assert_eq!(mask.voxels()[0], 1.);
            assert_eq!(mask.voxels()[2].to_bits(), value.to_bits());
        }
        mask.voxels_mut().fill(0.);
        assert_eq!(
            filter_islands(&mut mask, IslandSelection::Largest),
            Err(Error::EmptyMask)
        );
    }

    #[test]
    fn long_single_axis_regions_are_iterative() {
        for shape in [[32767, 1, 1], [1, 32767, 1], [1, 1, 32767]] {
            let mut mask = Volume::new(shape, vec![1.; 32767]).unwrap();
            mask.voxels_mut()[1] = 0.;
            filter_islands(&mut mask, IslandSelection::Largest).unwrap();
            assert_eq!(&mask.voxels()[..2], &[0., 0.]);
            assert!(mask.voxels()[2..].iter().all(|&v| v == 1.));
        }
    }
}
