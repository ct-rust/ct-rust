import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { renderSlice } from '../src/window.ts';

const data = readFileSync(new URL('../static/phantom.i16', import.meta.url));
const volume = new DataView(data.buffer, data.byteOffset, data.length);

test('the viewer includes 41 planes with low and high density inserts', () => {
  assert.equal(data.length, 128*128*41*2);
  const full = renderSlice(volume, 20, 0, 2100);
  assert.ok(full[0] < 10);
  assert.ok(full[27*128 + 64] > 250);
  assert.ok(full[64*128 + 27] < 50);
  assert.notDeepEqual(renderSlice(volume, 20, 40, 400), full);
  assert.notDeepEqual(renderSlice(volume, 40, 0, 2100), full);
});
test('unit width is a binary threshold', () => {
  const pixels = renderSlice(volume, 20, 300, 1);
  assert.deepEqual(new Set(pixels), new Set([0,255]));
});

test('each voxel plane projects nine samples before windowing', () => {
  for (const [plane, u, v, step] of [['xy',1,128,16384], ['xz',1,16384,128], ['yz',128,16384,1]]) {
    const row = 18;
    const col = 60;
    const start = 12;
    const values = Array.from({length:9}, (_,j) =>
      volume.getInt16(2*(col*u + row*v + (start+j)*step),true));
    const mean = values.reduce((sum,hu) => sum+hu,0)/9;
    for (const [mode,expected] of [['max',Math.max(...values)],['min',Math.min(...values)],['mean',mean]]) {
      const pixels = renderSlice(volume,start,0,2400,plane,mode);
      assert.equal(pixels.length, 128*(plane==='xy'?128:41));
      assert.equal(pixels[128*row+col], Math.round(255*((expected+0.5)/2399+0.5)));
    }
  }
  assert.throws(() => renderSlice(volume, 33, 0, 400, 'xy', 'max'), RangeError);
});
