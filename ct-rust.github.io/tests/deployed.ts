import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';

const site = 'https://ct-rust.github.io/';
const sample = 'https://github.com/ct-rust/ct-rust/raw/refs/heads/main/ct-cli/tests/fixtures/seg-45.zip';
const expected = await readFile(new URL('../static/phantom.i16', import.meta.url));

async function download(url: string) {
  const response = await fetch(url, { signal: AbortSignal.timeout(12_000) });
  assert.equal(response.status, 200, url);
  return Buffer.from(await response.arrayBuffer());
}

// GitHub Pages may still serve the previous deployment immediately after publishing.
for (let attempt = 1; ; attempt++) {
  try {
    const html = (await download(site)).toString('utf8');
    assert.ok(html.includes('<canvas'), 'Viewer canvas missing');
    assert.ok(html.includes('brew install ct-rust/tap/ct'), 'Homebrew command missing');
    assert.ok(html.includes('ct-v0.2.0'), 'Current release link missing');
    assert.ok(html.includes('JPEG-LS Lossless') && html.includes('JPEG 2000 Lossless'), 'Missing import formats');
    assert.ok(html.includes('scoop install ct'), 'Scoop command missing');
    assert.ok(html.includes('scan notice'), 'Chocolatey review notice missing');
    assert.ok(!html.includes('choco install ct --version=0.1.1'), 'Stale install advice');
    assert.ok(html.includes(sample), 'SEG sample link missing');
    const phantom = await download(site + 'phantom.i16');
    assert.ok(phantom.equals(expected), 'Published phantom differs from the tested volume');
    const zip = await download(sample);
    assert.equal(zip.readUInt32LE(0), 0x04034b50);
    assert.ok(zip.includes('mask.dcm') && zip.includes('study/DICOMDIR'), 'Incomplete SEG example');
    console.log('Verified the public viewer and downloads', { phantom: phantom.length, sample: zip.length });
    break;
  } catch (error) {
    if (attempt === 6) throw error;
    console.warn(error);
    await delay(10_000);
  }
}
