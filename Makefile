# Shortcuts for the commands in CONTRIBUTING.md. Run `make` to list them.
# Works with the make that ships with macOS (3.81).

CARGO := cargo
RUST := cd src-tauri &&
VERSION = $(shell node -p "require('./package.json').version")

.DEFAULT_GOAL := help
.PHONY: help install dev build check lint test fmt notices icons site version release clean

help: ## List the commands
	@awk -F ':.*## ' '/^[a-z]+:.*## / { printf "  make %-10s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

node_modules: package.json package-lock.json
	npm ci
	@touch node_modules

install: node_modules ## Install the npm packages

dev: node_modules ## Run the app with live reload
	npm run tauri dev

build: node_modules ## Create the installer for this system
	npm run tauri build

check: lint test ## Run everything CI runs

lint: node_modules ## Check types, formatting and common mistakes
	npm run build
	$(RUST) $(CARGO) fmt --check
	$(RUST) $(CARGO) clippy --all-targets --locked -- -D warnings

# The Rust code embeds dist/, so the interface has to be built first.
test: node_modules ## Run the tests
	npm test
	npm run build
	$(RUST) $(CARGO) test --locked

fmt: ## Format the Rust code
	$(RUST) $(CARGO) fmt

notices: node_modules ## Update THIRD_PARTY_NOTICES.md after changing dependencies
	@command -v cargo-about >/dev/null || $(CARGO) install cargo-about --locked --features cli
	npm run notices

icons: node_modules ## Recreate the app icons from docs/icon.svg
	npm run tauri icon docs/icon.svg
	rm -rf src-tauri/icons/android src-tauri/icons/ios src-tauri/icons/Square*.png src-tauri/icons/StoreLogo.png src-tauri/icons/64x64.png src-tauri/icons/icon.png

site: node_modules ## Build the website and show it at http://localhost:4000/budak/
	npm run site
	node site/serve.mjs

version: ## Set the version: make version V=0.2.0
	@echo "$(V)" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$$' || { echo "Usage: make version V=0.2.0"; exit 1; }
	npm version $(V) --no-git-tag-version --allow-same-version
	sed -i.bak 's/^version = ".*"/version = "$(V)"/' src-tauri/Cargo.toml && rm src-tauri/Cargo.toml.bak
	$(RUST) $(CARGO) update --package budak
	@echo "Now update CHANGELOG.md and commit."

release: ## Tag main with the current version and push the tag, which builds the installers
	@test "$$(git branch --show-current)" = main || { echo "Switch to main first."; exit 1; }
	@test -z "$$(git status --porcelain)" || { echo "Commit your changes first."; exit 1; }
	@git fetch --quiet origin main
	@test "$$(git rev-parse HEAD)" = "$$(git rev-parse origin/main)" || { echo "main and origin/main differ. Pull or push first."; exit 1; }
	@git rev-parse --quiet --verify "refs/tags/v$(VERSION)" >/dev/null || git tag -a "v$(VERSION)" -m "v$(VERSION)"
	@test "$$(git rev-parse "v$(VERSION)^{commit}")" = "$$(git rev-parse HEAD)" || { echo "v$(VERSION) already belongs to another commit. Set a new version."; exit 1; }
	git push origin "v$(VERSION)"

clean: ## Delete build output and installed packages
	rm -rf dist site/dist node_modules src-tauri/target
