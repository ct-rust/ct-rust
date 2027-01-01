# ct-process

Windowing, intensity statistics, normalization and masking for CT volumes.

`window(&volume, z, center, width)` returns a grayscale byte per voxel of
the selected x-y plane in row order. Slice numbers start at zero. Center
and width use the input units. Width must be at least 1.

`stats(&volume)` returns minimum, maximum and mean. `normalize(&mut volume)`
maps intensities to [0, 1], with zero for constant input.
`threshold(&mut volume, cutoff)` writes one for values at or above the
cutoff and zero elsewhere. Both transformations preserve geometry and
reject nonfinite values before making changes.

Use `window_slab(&volume, Plane::Xz, 5..14, Projection::Mean, 40., 400.)`
to average nine x-z planes before windowing. Ranges are half-open, and
the output preserves voxel order. `Plane::dimensions` returns the output
width, height and available plane count.

`measure(&volume, &mask)` summarizes selected intensities on an identical
grid. Count, range and mean are always returned. Sample standard deviation
requires two voxels. Volume in mm³ requires valid spatial calibration.

`resample_ras(&volume, 1.0, Interpolation::Linear, -1000.0)` creates a
1 mm isotropic RAS+ grid using a coded sform or, if absent, qform. The grid
covers input voxel centres and preserves world coordinates, including tilt.
Use `Interpolation::Nearest` and zero fill for label maps to avoid blending
class values. The transform must be invertible and spatial units known.
