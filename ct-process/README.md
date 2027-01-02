# ct-process

Windowing, intensity statistics, normalization and masking for CT volumes.

`window(&volume, z, center, width)` returns a grayscale byte per voxel of
the selected x-y plane in row order. Slice numbers start at zero. Center
and width use the input units. Width must be at least 1.

`stats(&volume)` returns minimum, maximum and mean. `normalize(&mut volume)`
maps intensities to [0, 1], with zero for constant input.
`threshold(&mut volume, cutoff)` writes one for values at or above the
cutoff and zero elsewhere. `threshold_range(&mut volume, lower, upper)`
selects an inclusive range. These transformations preserve geometry and
reject nonfinite values before making changes.

Filter binary masks in place with
`filter_islands(&mut mask, IslandSelection::Seed([90, 37, 20]))`.
The seed must be a zero-based foreground voxel. Only shared faces connect
voxels across the three axes. `IslandSelection::Largest` keeps one region,
breaking ties by the earliest voxel in storage order. It fails on an empty
mask. `IslandSelection::MinSize(n)` accepts a `NonZeroUsize` and keeps
all regions of at least `n` voxels. The result may be empty.

Use `window_slab(&volume, Plane::Xz, 5..14, Projection::Mean, 40., 400.)`
to average nine x-z planes before windowing. Ranges are half-open, and
the output preserves voxel order. `Plane::dimensions` returns the output
width, height and available plane count.

`window_overlay(&volume, &mask, Plane::Xz, 5..14, Projection::Mean, 40., 400.)`
returns interleaved RGB bytes. It tints a pixel orange when any of the
nine corresponding mask samples is one. The mask must be binary and match
the volume's shape and spatial metadata.

`measure(&volume, &mask)` summarizes selected intensities on an identical
grid. Count, range and mean are always returned. Sample standard deviation
requires two voxels. Volume in mm³ requires valid spatial calibration.

`locate(&mask)` returns a `Region` with foreground count, inclusive voxel
bounds and the centroid of selected voxel centres. The centroid in RAS+
millimetres is optional. A coded sform takes precedence over qform.

`crop(&volume, &mask, 4)` copies the bounding box of the mask and up to
four extra voxels on each face. Use `crop(&mask, &mask, 4)` to extract
the corresponding mask. Both operations require a nonempty binary mask
and identical input grids. Each coded transform keeps its linear part
and receives a new origin. No interpolation occurs.

`uncrop_mask(&mut original, &edited, 4)` replaces the cropped box in the
original bounding mask. Use the same margin as `crop` and a binary crop
with unchanged spatial metadata. Errors leave the original intact.
Clone the original first if you want to compare the result.

`compare_masks(&reference, &candidate)` counts foreground overlap and
voxels unique to each mask. Call `difference()` for the number of changed
voxels. `dice()` and `jaccard()` return `None` for two empty masks.
`compare_and_diff(&reference, &mut candidate)` returns the same counts
and replaces the candidate with a binary mask of all differences.
Both inputs must be binary and on identical grids.

`resample_ras(&volume, 1.0, Interpolation::Linear, -1000.0)` creates a
1 mm isotropic RAS+ grid using a coded sform or, if absent, qform. The grid
covers input voxel centres and preserves world coordinates, including tilt.
Use `Interpolation::Nearest` and zero fill for label maps to avoid blending
class values. The transform must be invertible and spatial units known.
