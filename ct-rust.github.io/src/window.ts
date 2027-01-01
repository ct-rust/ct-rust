export type Plane = 'xy' | 'xz' | 'yz';
export type Projection = 'single' | 'max' | 'min' | 'mean';

export function dimensions(plane: Plane) {
  // Strides in the source volume, in screen-column, screen-row, slice order.
  switch (plane) {
    case 'xy': return { rows: 128, depth: 41, du: 1, dv: 128, dk: 16384 };
    case 'xz': return { rows: 41, depth: 128, du: 1, dv: 16384, dk: 128 };
    case 'yz': return { rows: 41, depth: 128, du: 128, dv: 16384, dk: 1 };
  }
}

export function slabSize(projection: Projection) {
  return projection === 'single' ? 1 : 9;
}

// Match ct_process::window_slab on the shipped 128 × 128 × 41 synthetic volume.
export function renderSlice(volume: DataView, slice: number, center: number, width: number,
                            plane: Plane = 'xy', projection: Projection = 'single') {
  const { rows, depth, du, dv, dk } = dimensions(plane);
  const count = slabSize(projection);
  if (slice < 0 || slice + count > depth) throw new RangeError('Invalid slab');
  const pixels = new Uint8ClampedArray(128 * rows);
  for (let i = 0; i < pixels.length; i++) {
    const start = slice * dk + (i % 128) * du + Math.floor(i / 128) * dv;
    let hu = volume.getInt16(2 * start, true);
    for (let j = 1; j < count; j++) {
      const next = volume.getInt16(2 * (start + j * dk), true);
      if (projection === 'max') hu = Math.max(hu, next);
      else if (projection === 'min') hu = Math.min(hu, next);
      else hu += next;
    }
    if (projection === 'mean') hu /= count;
    const delta = hu - (center - 0.5);
    pixels[i] = width === 1
      ? (delta > 0 ? 255 : 0)
      : Math.round(255 * (delta / (width - 1) + 0.5));
  }
  return pixels;
}
