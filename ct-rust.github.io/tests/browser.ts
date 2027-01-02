import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { preview } from 'vite';

const server = await preview({ preview: { host: '127.0.0.1', port: 0 } });
try {
  const url = server.resolvedUrls?.local[0];
  assert.ok(url, 'Missing local preview URL');
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  try {
    for (const width of [1280, 375]) {
      const page = await browser.newPage({ viewport: { width, height: 900 } });
      const errors: string[] = [];
      page.on('pageerror', error => errors.push(error.message));
      page.setDefaultTimeout(10_000);
      await page.goto(url);
      const canvas = page.locator('canvas');
      await canvas.waitFor();
      await page.locator('figure .field p').waitFor({ state: 'detached' });
      const pixels = () => canvas.evaluate((node: HTMLCanvasElement) => node.toDataURL());
      const original = await pixels();
      const button = (name: string) => page.getByRole('button', { name, exact: true });
      await button('XZ').click();
      await button('max ×9').click();
      await button('Narrow').click();
      await page.getByRole('combobox').selectOption('band');
      assert.equal(await canvas.getAttribute('height'), '41');
      assert.notEqual(await pixels(), original);
      const slider = page.getByRole('slider');
      await slider.press('ArrowRight');
      assert.equal(await slider.inputValue(), '61');
      const commands = await page.locator('#start pre').innerText();
      for (const text of [
        '--plane xz', '--slice 61', '--projection max', '--slab 9',
        '--center 40', '--width 400', '--upper 700', '--mask band.nii.gz'
      ]) assert.ok(commands.includes(text), commands);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
      assert.deepEqual(errors, []);
      await page.close();
      console.log('Viewer controls and CLI example passed at width', width);
    }
  } finally {
    await browser.close();
  }
} finally {
  await server.close();
}
