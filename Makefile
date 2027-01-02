.PHONY: ci site export-pages github-pages publish
ci site export-pages github-pages:
	cargo xtask $@

publish: github-pages
