.PHONY: ci site export-pages github-pages publish
ci:
	bin/ci

site:
	cd ct-rust.github.io && pnpm install --frozen-lockfile && pnpm check && pnpm build

export-pages: site
	bin/export-pages

github-pages publish: site
	bin/publish-pages
