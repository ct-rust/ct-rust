<script lang="ts">
  import { Header, Footer, SkipLink, NavigationMenu } from '@lilydesignsystem/svelte-headless';
  import Viewer from './Viewer.svelte';
  import './site.css';
  import { slabSize, type Plane, type Projection } from '../window';
  let plane = $state<Plane>('xy');
  let projection = $state<Projection>('single');
  const slabArgs = $derived(projection === 'single' ? '' : ` --slab ${slabSize(projection)} --projection ${projection}`);
  const repo = 'https://github.com/ct-rust/ct-rust';
  let slice = $state(20);
  let center = $state(0);
  let width = $state(2100);
  const crates = [
    ['ct', 'Combine the libraries and install the ct command.'],
    ['ct-core', 'Store a 3D grid, index voxels, and access spatial metadata.'],
    ['ct-dicom', 'Import classic or Enhanced CT and export a binary DICOM SEG mask.'],
    ['ct-nifti', 'Read scaled samples and write float32 NIfTI-1 volumes.'],
    ['ct-process', 'Resample, project a slab, apply a window, threshold and measure a mask.'],
    ['ct-fake', 'Generate a repeatable phantom with eight density inserts and seeded noise.'],
    ['ct-cli', 'Run the same commands from the ct and ct-cli binaries.']
  ];
  const example = `fn main() -> ct::nifti::Result<()> {
    let mut scan = ct::nifti::read("scan.nii.gz")?;
    let stats = ct::process::stats(&scan)?;
    println!("Mean intensity = {}", stats.mean);
    ct::process::threshold(&mut scan, 300.)?;
    ct::nifti::write("mask.nii.gz", &scan)
}`;
</script>
<svelte:head><title>CT Rust · Computed tomography tools for Rust</title></svelte:head>
<SkipLink href="#main" label="Skip to main content" />
<Header label="Site header">
  <div class="wrap head">
    <a class="brand" href="/"><img width="38" height="38" src="/mark.svg" alt="" />CT Rust</a>
    <NavigationMenu label="Main">
      <a href="#start">Quick start</a><a href="#crates">Crates</a><a href="#install">Install</a><a href={repo}>GitHub ↗</a>
    </NavigationMenu>
  </div>
</Header>
<main class="wrap" id="main">
  <section class="hero">
    <div>
      <p class="eyebrow">Computed tomography</p>
      <h1>CT images<br/>in Rust<span>.</span></h1>
      <p class="lead">Import DICOM CT, explore 3D volumes and export masks with seven Rust crates and one command.</p>
      <div class="actions"><a href="#start">Get started ↓</a><a href="#library">Rust example →</a></div>
      <p class="hint">Choose a plane, try a nine-slice projection, and adjust the window. The command below follows your selections.</p>
    </div>
    <Viewer bind:plane bind:projection bind:slice bind:center bind:width />
  </section>
  <section id="start">
    <div>
      <p class="eyebrow">Quick start</p>
      <h2>Export a slice</h2>
      <p>From the workspace root, use Rust 1.99 or later. Generate the viewer’s test volume and export the {plane.toUpperCase()} view starting at slice {slice} with a center of {center} and a width of {width}.</p>
      <p>Use a fresh filename each time. The CLI preserves existing files.</p>
    </div>
    <pre><code><span># Install from the checkout</span>
cargo install --locked --path ct

<span># Generate 41 slices and inspect the volume</span>
ct fake --shape 128,128,41 --seed 42 -o scan.nii.gz
ct info scan.nii.gz

<span># Export the selected view</span>
ct window scan.nii.gz {plane}-{projection}-{slice}-{width}.png \
  --plane {plane} --slice {slice}{slabArgs} --center {center} --width {width}</code></pre>
  </section>
  <section id="workflow">
    <div>
      <p class="eyebrow">Command line</p>
      <h2>Measure a region</h2>
      <p>Choose one classic or Enhanced CT series. Supported inputs include native little-endian, RLE Lossless and selected JPEG Lossless images. The importer sorts frames by position.</p>
      <p>The example threshold selects a region. Measure its volume in mm³ and intensity statistics on the original grid. Verify the source before exporting SEG. The output retains identifying UIDs.</p>
      <p>Resample to align the axes with right, anterior and superior directions. Use <code>--labels</code> for masks to preserve discrete values.</p>
      <p><a href={repo+'/tree/main/ct-dicom'}>Check supported inputs ↗</a></p>
    </div>
    <pre><code><span># Import a supported series</span>
ct import series volume.nii.gz

<span># Select voxels and measure the original data</span>
ct threshold volume.nii.gz region.nii.gz --cutoff 300
ct measure volume.nii.gz region.nii.gz --json

<span># Export on the original grid</span>
ct seg series region.nii.gz region.dcm \
  --algorithm "ct threshold"

<span># Create a separate 1 mm grid</span>
ct resample volume.nii.gz ras.nii.gz --spacing 1
ct resample region.nii.gz labels.nii.gz --spacing 1 --labels</code></pre>
  </section>
  <section id="library">
    <div>
      <p class="eyebrow">Rust example</p>
      <h2>Make a mask</h2>
      <p>Enable <code>nifti</code> and <code>process</code> to use this example. It assigns one to voxels at or above 300 and zero to the rest. The output keeps the input’s spatial calibration.</p>
      <p><a href={repo+'/blob/main/spec/index.md'}>Format and processing details ↗</a></p>
    </div>
    <pre><code>{example}</code></pre>
  </section>
  <section id="crates">
    <div>
      <p class="eyebrow">Workspace</p>
      <h2>Choose your crates</h2>
      <p>The wrapper includes all features by default. Use <code>default-features = false</code> for the core model and opt into <code>dicom</code>, <code>nifti</code>, <code>process</code>, <code>fake</code>, or <code>cli</code>.</p>
    </div>
    <dl>
      {#each crates as [name, description]}
        <div><dt><a href={repo+'/tree/main/'+name}>{name} ↗</a></dt><dd>{description}</dd></div>
      {/each}
    </dl>
  </section>
  <section id="install">
    <div>
      <p class="eyebrow">Installation</p>
      <h2>Package channels</h2>
      <p>Use the checkout command today. The registry name <code>ct</code> already exists on crates.io. These other commands require project releases and a configured package source.</p>
      <p><a href={repo+'/blob/main/INSTALL.md'}>Read the installation guide ↗</a></p>
    </div>
    <dl>
      {#each [['Cargo','cargo install --locked --path ct'],['Homebrew','brew install ct'],['Chocolatey','choco install ct'],['Scoop','scoop install ct'],['APT','sudo apt install ct']] as [tool,cmd]}
        <div><dt>{tool}</dt><dd><code>{cmd}</code></dd></div>
      {/each}
    </dl>
  </section>
</main>
<Footer label="Site footer">
  <div class="wrap">
    <strong>CT Rust</strong>
    <p>For research and software testing. No clinical validation. Use synthetic images for examples and issue reports.</p>
    <a href={repo+'/blob/main/LICENSE.md'}>MIT license ↗</a>
  </div>
</Footer>
