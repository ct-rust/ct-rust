//! Resample a volume onto a millimetre RAS+ lattice in its coded world space.
use ct_core::{Error, Geometry, Volume, voxel_count};
use std::array::from_fn;
type Matrix = [[f64; 3]; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interpolation {
    /// Continuous intensity images.
    Linear,
    /// Discrete masks or labels. Ties round towards the higher index.
    Nearest,
}

fn transform(g: &Geometry) -> Result<([[f64; 4]; 3], i16), Error> {
    let unit = match g.units {
        1 => 1000.,
        2 => 1.,
        3 => 0.001,
        _ => return Err(Error::InvalidGeometry),
    };
    let (rows, code) = if g.sform_code > 0 {
        (g.affine.map(|r| r.map(f64::from)), g.sform_code)
    } else if g.qform_code > 0 {
        let [mut b, mut c, mut d] = g.quaternion.map(f64::from);
        let norm = b * b + c * c + d * d;
        if norm > 1. + 1e-5 || !matches!(g.qfac, 1. | -1.) || g.spacing.iter().any(|s| *s <= 0.) {
            return Err(Error::InvalidGeometry);
        }
        let a = if norm > 1. {
            b /= norm.sqrt();
            c /= norm.sqrt();
            d /= norm.sqrt();
            0.
        } else {
            (1. - norm).sqrt()
        };
        let [sx, sy, sz] = g.spacing.map(f64::from);
        let sz = sz * f64::from(g.qfac);
        let [x, y, z] = g.offset.map(f64::from);
        (
            [
                [
                    (1. - 2. * (c * c + d * d)) * sx,
                    2. * (b * c - a * d) * sy,
                    2. * (b * d + a * c) * sz,
                    x,
                ],
                [
                    2. * (b * c + a * d) * sx,
                    (1. - 2. * (b * b + d * d)) * sy,
                    2. * (c * d - a * b) * sz,
                    y,
                ],
                [
                    2. * (b * d - a * c) * sx,
                    2. * (c * d + a * b) * sy,
                    (1. - 2. * (b * b + c * c)) * sz,
                    z,
                ],
            ],
            g.qform_code,
        )
    } else {
        return Err(Error::InvalidGeometry);
    };
    if !rows.iter().flatten().all(|v| v.is_finite()) {
        return Err(Error::InvalidGeometry);
    }
    Ok((rows.map(|r| r.map(|v| v * unit)), code))
}

fn inverse([[a, b, c, _], [d, e, f, _], [g, h, i, _]]: [[f64; 4]; 3]) -> Result<Matrix, Error> {
    let adj = [
        [e * i - f * h, c * h - b * i, b * f - c * e],
        [f * g - d * i, a * i - c * g, c * d - a * f],
        [d * h - e * g, b * g - a * h, a * e - b * d],
    ];
    let det = a * adj[0][0] + b * adj[1][0] + c * adj[2][0];
    let scale = (a * a + b * b + c * c).sqrt()
        * (d * d + e * e + f * f).sqrt()
        * (g * g + h * h + i * i).sqrt();
    if det.abs() <= scale * 1e-10 {
        return Err(Error::InvalidGeometry);
    }
    Ok(adj.map(|r| r.map(|v| v / det)))
}

fn sample(volume: &Volume, mut p: [f64; 3], mode: Interpolation, fill: f32) -> f32 {
    let shape = volume.shape();
    for (coord, n) in p.iter_mut().zip(shape) {
        let last = (n - 1) as f64;
        if *coord < -0.5 || *coord > last + 0.5 {
            return fill;
        }
        *coord = coord.clamp(0., last);
    }
    if mode == Interpolation::Nearest {
        return volume.get(p.map(|v| v.round() as usize)).unwrap_or(fill);
    }
    let [x, y, z] = p;
    let [nx, ny, nz] = shape;
    let index = |x, y, z| f64::from(volume.voxels()[x + nx * (y + ny * z)]);
    let (i, j, k) = (x as usize, y as usize, z as usize);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let row = |j, k| lerp(index(i, j, k), index((i + 1).min(nx - 1), j, k), x.fract());
    let plane = |k| lerp(row(j, k), row((j + 1).min(ny - 1), k), y.fract());
    lerp(plane(k), plane((k + 1).min(nz - 1)), z.fract()) as f32
}

/// Isotropic RAS+ output covering the input voxel centres. A half-voxel
/// border uses edge replication. Outside that support the value is `fill`.
/// A coded sform takes precedence over qform. Units must be known.
pub fn resample_ras(
    volume: &Volume,
    spacing_mm: f32,
    mode: Interpolation,
    fill: f32,
) -> Result<Volume, Error> {
    if !spacing_mm.is_finite() || spacing_mm <= 0. {
        return Err(Error::InvalidGeometry);
    }
    if !fill.is_finite() || !volume.voxels().iter().all(|v| v.is_finite()) {
        return Err(Error::NonFinite);
    }
    let (m, code) = transform(&volume.geometry)?;
    let inv = inverse(m)?;
    let spacing = f64::from(spacing_mm);
    let mut shape = [0; 3];
    let mut origin = [0.; 3];
    let mut affine = [[0.; 4]; 3];
    for i in 0..3 {
        // Each negative column contribution moves the low corner.
        let mut span = 0.;
        origin[i] = m[i][3];
        for (j, n) in volume.shape().into_iter().enumerate() {
            let extent = m[i][j] * (n - 1) as f64;
            origin[i] += extent.min(0.);
            span += extent.abs();
        }
        let steps = span / spacing;
        if steps > 32766.000001 || !(origin[i] as f32).is_finite() {
            return Err(Error::Dimensions);
        }
        shape[i] = (steps - 1e-6).ceil() as usize + 1;
        affine[i][i] = spacing_mm;
        affine[i][3] = origin[i] as f32;
    }
    let mut values = Vec::with_capacity(voxel_count(shape)?);
    let [w, h, d] = shape;
    for k in 0..d {
        for j in 0..h {
            for i in 0..w {
                let [x, y, z]: [f64; 3] =
                    from_fn(|axis| origin[axis] - m[axis][3] + [i, j, k][axis] as f64 * spacing);
                values.push(sample(
                    volume,
                    inv.map(|[a, b, c]| a * x + b * y + c * z),
                    mode,
                    fill,
                ));
            }
        }
    }
    let mut out = Volume::new(shape, values)?;
    out.geometry = Geometry {
        spacing: [spacing_mm; 3],
        sform_code: code,
        affine,
        ..Geometry::default()
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tilted_and_anisotropic() {
        let mut v = Volume::new([2, 1, 2], vec![0., 2., 10., 12.]).unwrap();
        v.geometry.affine = [[2., 0., 1., -4.], [0., 1., 0., 3.], [0., 0., 2., 0.]];
        let aligned = resample_ras(&v, 1., Interpolation::Linear, -1000.).unwrap();
        assert_eq!(aligned.shape(), [4, 1, 3]);
        assert_eq!(aligned.get([1, 0, 1]), Some(5.5));
        assert_eq!(aligned.get([3, 0, 2]), Some(12.));
        assert_eq!(aligned.geometry.affine[0], [1., 0., 0., -4.]);
        let labels = resample_ras(&v, 1., Interpolation::Nearest, 0.).unwrap();
        assert!(labels.voxels().iter().all(|x| v.voxels().contains(x)));
    }
    #[test]
    fn qform_reflection_and_invalid_inputs() {
        let mut v = Volume::new([1, 1, 2], vec![0., 8.]).unwrap();
        v.geometry.sform_code = 0;
        v.geometry.qform_code = 1;
        v.geometry.qfac = -1.;
        v.geometry.units = 3;
        v.geometry.spacing = [1000., 1000., 2000.];
        let out = resample_ras(&v, 1., Interpolation::Linear, 0.).unwrap();
        assert_eq!(out.voxels(), [8., 4., 0.]);
        assert_eq!(out.geometry.affine[2], [0., 0., 1., -2.]);
        for spacing in [0., f32::NAN, 1e-8] {
            assert!(resample_ras(&v, spacing, Interpolation::Linear, 0.).is_err());
        }
        v.geometry.sform_code = 1;
        v.geometry.affine[2] = [0.; 4];
        assert!(resample_ras(&v, 1., Interpolation::Linear, 0.).is_err());
    }
}
