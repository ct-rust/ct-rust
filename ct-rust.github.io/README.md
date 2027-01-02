# CT Rust documentation

This is the source of the CT Rust GitHub Pages site. The workspace keeps the
editable copy in `ct-rust.github.io/`. The standalone repository contains this
directory and deploys its own static build through GitHub Actions on pushes
to `main`.

Use Node 26 and pnpm. Run `pnpm install --frozen-lockfile`, then `pnpm dev`.
Run `pnpm check` for Svelte diagnostics and viewer tests. `pnpm build`
prerenders the site under `build/` with SvelteKit 3 and the static adapter.
The site uses Lily Design System's Svelte headless components.
Run `pnpm test:browser` after the build with Google Chrome installed.
It exercises the preview at desktop and mobile widths and checks that
the command example follows the viewer controls.

## Synthetic viewer

The viewer reads 41 planes of 128 × 128 signed little-endian 16-bit values.
It fetches only the included phantom. Regenerate it in the Rust workspace
with `cargo run --locked -p ct-fake --example preview`. Plane, projection and window
controls update both the display and the shell example. Projections
combine nine contiguous slices before windowing. Choose **≥ 300 HU** or
**300–700 HU** under Highlight to tint pixels orange when any corresponding
sample meets the selected limits. The example then includes `ct threshold`
and `ct window --mask`. The viewer preserves storage order and accepts no
uploaded files. The separate `ct islands` example uses Rust to isolate the
insert at (90, 37, 20) from the line pattern.

## Publication

From the Rust workspace root, `make export-pages` builds and exports the
site to a separate Git repository in `target/ct-rust.github.io` and writes
a portable Git bundle beside it. `make github-pages` uses GitHub CLI and
SSH to publish to `ct-rust/ct-rust.github.io`. It creates the public repo
and enables Pages via Actions on first publication. Subsequent updates
use normal fast-forward pushes. Keep edits in the workspace.

After deployment, `node tests/deployed.ts` checks the public viewer HTML,
installation commands and SEG download. It compares the published phantom
with the exact bytes used by the local viewer tests.

Adapted from the MRI Rust site infrastructure under the [MIT license](LICENSE.md).
