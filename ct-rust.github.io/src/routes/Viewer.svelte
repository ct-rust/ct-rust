<script lang="ts">
  import { onMount } from 'svelte';
  import { dimensions, renderPreview, slabSize, type Overlay, type Plane, type Projection } from '../window';
  const presets = [
    { label: 'Full', center: 0, width: 2100 },
    { label: 'Low', center: -500, width: 1200 },
    { label: 'Narrow', center: 40, width: 400 },
    { label: 'High', center: 500, width: 1500 }
  ];
  let { slice = $bindable(), center = $bindable(), width = $bindable(),
    plane = $bindable(), projection = $bindable(), overlay = $bindable() }:
    { slice: number; center: number; width: number; plane: Plane; projection: Projection; overlay: Overlay } = $props();
  const overlays: Record<Overlay, string> = { off: 'Off', high: '≥ 300 HU', band: '300–700 HU' };
  const planes: Plane[] = ['xy', 'xz', 'yz'];
  const views: Projection[] = ['single', 'max', 'min', 'mean'];
  const size = $derived(dimensions(plane));
  const last = $derived(size.depth - slabSize(projection));
  function choose(next: Plane, view: Projection) {
    const midpoint = slice + (slabSize(projection) - 1) / 2;
    const nextDepth = dimensions(next).depth;
    const mid = next === plane ? midpoint : Math.floor(nextDepth / 2);
    slice = Math.min(nextDepth - slabSize(view), Math.max(0, mid - (slabSize(view) - 1) / 2));
    plane = next;
    projection = view;
  }
  let canvas: HTMLCanvasElement;
  let volume = $state<DataView>();
  let failed = $state(false);
  onMount(() => {
    fetch('/phantom.i16').then(response => response.arrayBuffer()).then(buffer => {
      if (buffer.byteLength !== 2*128*128*41) throw Error();
      volume = new DataView(buffer);
    }).catch(() => failed = true);
  });
  $effect(() => {
    if (!volume) return;
    const context = canvas.getContext('2d');
    if (!context) { failed = true; return; }
    const image = context.createImageData(128, size.rows);
    image.data.set(renderPreview(volume, slice, center, width, plane, projection, overlay));
    context.putImageData(image,0,0);
  });
</script>

<figure>
  <div class="bar"><strong><i></i> Synthetic phantom</strong><span>CT-FAKE / 42</span></div>
  <div class="field">
    <canvas bind:this={canvas} width="128" height={size.rows} aria-label={`${plane.toUpperCase()} view of a synthetic CT phantom. Overlay ${overlays[overlay]}`}></canvas>
    {#if !volume || failed}<p>{failed ? 'Preview unavailable' : 'Loading slices…'}</p>{/if}
    <span class="top">{plane.toUpperCase()}<br/>128 × {size.rows}</span>
    <span class="bottom">C {center}<br/>W {width}</span>
  </div>
  <figcaption>
    <div class="controls">
      <label for="slice">{projection === 'single' ? 'Slice' : 'First slice'}</label>
      <input id="slice" type="range" min="0" max={last} bind:value={slice} />
      <output for="slice">{String(slice).padStart(2,'0')} / {last}</output>
    </div>
    <div class="presets axes" role="group" aria-label="Voxel plane">
      {#each planes as p}
        <button aria-pressed={plane === p} onclick={() => choose(p,projection)}>{p.toUpperCase()}</button>
      {/each}
    </div>
    <div class="presets" role="group" aria-label="Single slice or nine-slice projection">
      {#each views as v}
        <button aria-pressed={projection === v} onclick={() => choose(plane,v)}>{v === 'single' ? 'Single' : v + ' ×9'}</button>
      {/each}
    </div>
    <div class="presets" role="group" aria-label="Window presets">
      {#each presets as preset}
        <button aria-pressed={center===preset.center} onclick={() => {center=preset.center; width=preset.width;}}>{preset.label}</button>
      {/each}
    </div>
    <label class="overlay">Highlight{projection === 'single' ? '' : ' on any slice'}
      <select bind:value={overlay}>
        {#each Object.entries(overlays) as [mode, label]}
          <option value={mode}>{label}</option>
        {/each}
      </select>
    </label>
  </figcaption>
</figure>

<style>
  figure { margin:0; background:#1b2626; color:#fff; border-radius:16px; overflow:hidden; box-shadow:0 16px 32px #20292917; font:13px var(--mono) }
  .bar,.controls { display:flex; align-items:center; justify-content:space-between; gap:14px }
  .bar { padding:16px 22px; color:#b5c4c3; font-size:12px }
  strong { color:#fff; font:600 15px system-ui }
  i { display:inline-block; margin-right:6px; background:#ff814f; width:8px; height:8px; border-radius:50% }
  .field { display:grid; place-items:center; position:relative; background:#040606; height:clamp(250px,30vw,338px); padding:9px }
  canvas { width:min(78%,clamp(232px,28vw,320px)); display:block }
  .field span { position:absolute; font-size:11px; color:#bad0cd; line-height:1.6 }
  .top { top:16px; left:20px }
  .bottom { right:20px; bottom:16px; text-align:right }
  .field p { position:absolute; color:white }
  figcaption { padding:18px 22px 22px }
  input { accent-color:#ff814f; cursor:pointer }
  input[type=range] { flex:1; min-width:0 }
  .overlay { display:flex; align-items:center; gap:9px; margin-top:14px; cursor:pointer; color:#e2eae9 }
  select { margin-left:auto; color:inherit; font:inherit; background:#303c3d; padding:7px; border:1px solid #728483; border-radius:5px; cursor:pointer }
  .presets { display:grid; grid-template-columns:repeat(4,1fr); margin-top:10px; gap:6px }
  .axes { grid-template-columns:repeat(3,1fr) }
  button { color:#e2eae9; padding:8px 0; background:#303c3d; border:none; font:inherit; cursor:pointer; border-radius:5px }
  button:hover { background:#455556 }
  button[aria-pressed=true] { background:#ff895c; color:#201400; font-weight:bold }
  @media(max-width:450px){ .bar,figcaption { padding:14px } .bar { font-size:10px } .field span { font-size:10px } }
</style>
