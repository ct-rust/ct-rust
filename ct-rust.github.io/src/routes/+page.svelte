<script lang="ts">
  import { Header, Footer, SkipLink, NavigationMenu } from '@lilydesignsystem/svelte-headless';
  import Viewer from './Viewer.svelte';
  import './site.css';
  import { slabSize, type Overlay, type Plane, type Projection } from '../window';
  let plane = $state<Plane>('xy');
  let projection = $state<Projection>('single');
  let overlay = $state<Overlay>('off');
  const masked = $derived(overlay !== 'off');
  const maskFile = $derived(overlay === 'band' ? 'band.nii.gz' : 'mask.nii.gz');
  const slabArgs = $derived(projection === 'single' ? '' : ` --slab ${slabSize(projection)} --projection ${projection}`);
  const repo = 'https://github.com/ct-rust/ct-rust';
  let slice = $state(20);
  let center = $state(0);
  let width = $state(2100);
  const crates = [
    ['ct', 'Combine the libraries and install the ct command.'],
    ['ct-core', 'Store a 3D grid, index voxels, and access spatial metadata.'],
    ['ct-dicom', 'Import classic or Enhanced CT, generate test studies, and read or write overlapping binary SEG masks.'],
    ['ct-nifti', 'Read scaled samples and write float32 NIfTI-1 volumes.'],
    ['ct-process', 'Resample, project a slab, apply a window, and crop, measure or compare regions.'],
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
    <Viewer bind:plane bind:projection bind:slice bind:center bind:width bind:overlay />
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
ct info scan.nii.gz{masked ? `\nct threshold scan.nii.gz ${maskFile} --cutoff 300${overlay === 'band' ? ' --upper 700' : ''}` : ''}

<span># Export the selected view</span>
ct window scan.nii.gz {plane}-{projection}-{slice}-{width}{masked ? '-' + overlay : ''}.png \
  --plane {plane} --slice {slice}{slabArgs} --center {center} --width {width}{masked ? ' --mask ' + maskFile : ''}</code></pre>
  </section>
  <section id="islands">
    <div>
      <p class="eyebrow">Synthetic example</p>
      <h2>Isolate one insert</h2>
      <p>Choose 300–700 HU in the viewer. This range selects the line pattern and one insert. The seed at voxel (90, 37, 20) keeps only the insert, reducing the mask from 19,769 to 8,996 voxels.</p>
      <p>Regions connect through shared voxel faces. Use <code>--largest</code> to keep the biggest region or <code>--min-size 100</code> to keep all regions of at least 100 voxels.</p>
      <p>The insert spans (80, 28, 0) through (99, 47, 40). Adding a four-voxel margin yields a 28 × 28 × 41 crop. The margin stops at the scan boundary. Crop the mask with the same margin to keep the grids aligned.</p>
    </div>
    <pre><code><span># Use the scan from the quick start</span>
ct threshold scan.nii.gz candidates.nii.gz --cutoff 300 --upper 700
ct islands candidates.nii.gz insert.nii.gz --seed 90,37,20
ct measure scan.nii.gz insert.nii.gz --json
ct window scan.nii.gz insert.png --slice 20 --mask insert.nii.gz

<span># Find the bounds and preserve the physical centroid</span>
ct locate insert.nii.gz --json
ct crop scan.nii.gz insert.nii.gz detail.nii.gz --margin 4
ct crop insert.nii.gz insert.nii.gz detail-mask.nii.gz --margin 4
ct locate detail-mask.nii.gz --json
ct window detail.nii.gz detail.png --mask detail-mask.nii.gz</code></pre>
  </section>
  <section id="compare">
    <div>
      <p class="eyebrow">Mask comparison</p>
      <h2>See what changed</h2>
      <p>Apply a stricter cutoff to the cropped scan. Restore the result with the original full-size mask and the same four-voxel margin.</p>
      <p>The new mask keeps 4,810 voxels and removes 4,186. The difference mask highlights the changes in orange on the original scan. Use the Dice and Jaccard scores to summarize overlap, or check <code>difference</code> for an exact match.</p>
    </div>
    <pre><code><span># Return the edited mask to the original grid</span>
ct threshold detail.nii.gz edited.nii.gz --cutoff 450
ct uncrop-mask edited.nii.gz insert.nii.gz full.nii.gz --margin 4

<span># Save all changed voxels and inspect slice 20</span>
ct compare insert.nii.gz full.nii.gz \
  --difference changes.nii.gz --json
ct window scan.nii.gz changes.png --mask changes.nii.gz --slice 20</code></pre>
  </section>
  <section id="workflow">
    <div>
      <p class="eyebrow">Command line</p>
      <h2>Measure a region</h2>
      <p>Start in an empty directory. Generate the viewer’s phantom as 41 classic CT slices and a DICOMDIR index. No patient files are needed.</p>
      <p>Measure a region on the original grid, then export and restore a binary segmentation. Check that <code>difference</code> is zero. Keep the original study for both SEG commands. The seed repeats the pixels, while each export assigns new identifiers.</p>
      <p>For other studies, replace <code>study/DICOMDIR</code> with an index or a folder of CT files. Add <code>--recursive</code> for nested folders. Keep outputs outside the input directory.</p>
      <p><a href={repo+'/releases/tag/ct-v0.2.0'}>CT 0.2.0</a> adds JPEG-LS Lossless (.80) and JPEG 2000 Lossless (.90) for classic and Enhanced CT. Use the same import command for signed and unsigned 12–16 bit scans. See <a href={repo+'/blob/main/ct-dicom/README.md#import'}>supported DICOM encodings</a>.</p>
      <p>For multiple series, add a unique <code>--series-number</code> from the listing to the import and both SEG commands. For repeated or missing numbers, use <code>--series-from study/member.dcm</code>. SEG retains identifying UIDs.</p>
      <p>Use <code>--add-mask</code> for additional masks from the same algorithm. List their numbers with <code>ct segments</code> and import one with <code>--segment-number</code>. Use <code>--labels</code> when resampling masks.</p>
      <p><a href={repo+'/raw/refs/heads/main/ct-cli/tests/fixtures/seg-45.zip'}>Download a synthetic CT and SEG sample (ZIP)</a> to check another reader. Expect 37 selected voxels, including all five in the final row.</p>
      <p><a href={repo+'/tree/main/ct-dicom'}>Check supported inputs ↗</a></p>
    </div>
    <pre><code><span># Generate and import a synthetic study</span>
ct fake --dicom study --shape 128,128,41 --seed 42
ct series study/DICOMDIR
ct import study/DICOMDIR volume.nii.gz

<span># Select voxels and measure the original data</span>
ct threshold volume.nii.gz region.nii.gz --cutoff 300
ct measure volume.nii.gz region.nii.gz --json

<span># Export on the original grid</span>
ct seg study/DICOMDIR region.nii.gz region.dcm \
  --algorithm "ct threshold"

<span># Read back the mask and inspect its alignment</span>
ct segments region.dcm --json
ct import-seg study/DICOMDIR region.dcm restored.nii.gz
ct compare region.nii.gz restored.nii.gz --json
ct window volume.nii.gz check.png --mask restored.nii.gz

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
      <p>Use the <a href="https://github.com/ct-rust/homebrew-tap">public Homebrew tap</a> on macOS or Linux. For a source build, run the Cargo command in the workspace.</p>
      <p>On Windows x64, add the <a href="https://github.com/ct-rust/scoop-bucket">CT Scoop bucket</a> first. The <a href="https://github.com/microsoft/winget-pkgs/pull/525948">WinGet submission</a> is under review. Defer installing Chocolatey v0.1.1 while its <a href={repo+'/blob/main/packaging/README.md#review-a-chocolatey-scan'}>scan notice</a> is investigated.</p>
      <p>For Debian and Ubuntu, choose the amd64 or arm64 package from the <a href={repo+'/releases/tag/ct-v0.2.0'}>release downloads</a>. Verify the checksum before installation.</p>
      <p><a href={repo+'/blob/main/INSTALL.md'}>Read the installation guide ↗</a></p>
    </div>
    <dl>
      {#each [['Cargo','cargo install --locked --path ct'],['Homebrew','brew install ct-rust/tap/ct'],['Scoop','scoop bucket add ct-rust https://github.com/ct-rust/scoop-bucket'],['Windows x64','scoop install ct'],['Debian amd64','sudo apt install ./ct_0.2.0_amd64.deb'],['Debian arm64','sudo apt install ./ct_0.2.0_arm64.deb']] as [tool,cmd]}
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
