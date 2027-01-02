//! Shared NIfTI voxel-to-world mappings. Keep native units until reporting
//! physical coordinates or resampling onto a millimetre grid.
use ct_core::{Error, Geometry};

type Matrix = [[f64; 3]; 3];
type Affine = [[f64; 4]; 3];

fn qform(g: &Geometry) -> Result<Affine, Error> {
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
    Ok([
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
    ])
}

fn sform(g: &Geometry) -> Affine {
    g.affine.map(|r| r.map(f64::from))
}

pub(super) fn transform(g: &Geometry) -> Result<(Affine, i16), Error> {
    let unit = match g.units {
        1 => 1000.,
        2 => 1.,
        3 => 0.001,
        _ => return Err(Error::InvalidGeometry),
    };
    let (rows, code) = if g.sform_code > 0 {
        (sform(g), g.sform_code)
    } else if g.qform_code > 0 {
        (qform(g)?, g.qform_code)
    } else {
        return Err(Error::InvalidGeometry);
    };
    Ok((rows.map(|r| r.map(|v| v * unit)), code))
}

pub(super) fn inverse(rows: Affine) -> Result<Matrix, Error> {
    if !rows.iter().flatten().all(|v| v.is_finite()) {
        return Err(Error::InvalidGeometry);
    }
    let [[a, b, c, _], [d, e, f, _], [g, h, i, _]] = rows;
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

pub(super) fn map_point(rows: Affine, [x, y, z]: [f64; 3]) -> [f64; 3] {
    rows.map(|[a, b, c, t]| a * x + b * y + c * z + t)
}

// Translate each coded transform in its own world space. They may differ.
pub(super) fn shifted(g: &Geometry, start: [usize; 3]) -> Result<Geometry, Error> {
    let origin = |rows| {
        inverse(rows)?;
        let point = map_point(rows, start.map(|i| i as f64)).map(|x| x as f32);
        point
            .into_iter()
            .all(f32::is_finite)
            .then_some(point)
            .ok_or(Error::InvalidGeometry)
    };
    let mut out = g.clone();
    if g.sform_code > 0 {
        for (row, t) in out.affine.iter_mut().zip(origin(sform(g))?) {
            row[3] = t;
        }
    }
    if g.qform_code > 0 {
        out.offset = origin(qform(g)?)?;
    }
    Ok(out)
}
