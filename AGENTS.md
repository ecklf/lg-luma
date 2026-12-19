# Luma agent context

## Project

Luma is a native Rust/SDL2/OpenGL ES 2 launcher for rooted LG webOS TVs. Rust source is in
`src/`, original assets/translations in `assets/`, shared vector geometry in `vector-geometry/`,
the host SVG compiler in `tools/vector-assets/`, packaging/tooling in `tools/`, and desktop smoke
scripts in `tests/`. There is no React/JSX/browser application. Read `development.md` for details.

Use pnpm, Oxlint and Oxfmt for build tools; Cargo/rustfmt/Clippy for Rust. `nix develop` supplies
pinned Rust 1.93, ARMv7 std, Node 24, pnpm 10.34.5, SDL2, woff2 and Python/fontTools. The webOS
SDK is separate: run `pnpm sdk` once. Nix and the ARM build detect it automatically unless
`WEBOS_NDK` points to a custom SDK.

```sh
pnpm install --frozen-lockfile
pnpm format:check
pnpm check
pnpm test
pnpm assets
pnpm test:smoke
pnpm run package
```

When only Markdown (`.md`) files are updated, do not run checks, including formatting, lint,
builds or tests.

`pnpm check` does not execute tests. `pnpm test` is workspace unit tests; smoke scripts render
desktop OpenGL and mock weather HTTP. Linux can use `xvfb-run -a pnpm test:smoke`. Tests must not
contact real weather APIs or a TV. Respect any user instruction to use manual TV verification
instead of running automated tests. Builds/lint may still be run. Do not claim hardware behavior
from desktop checks. Add a `pnpm changeset` file for release-worthy changes and leave version
bumps to the automated Version Packages PR. Its `pnpm version:release` command synchronizes
`package.json`, `appinfo.json`, the root `Cargo.toml`, the `luma` entry in `Cargo.lock` and README
IPK examples. Supporting Rust crates retain independent versions. `pnpm version:check` checks
consistency without writing files. Code or behavior changes should use semantic versioning:
patch for backward-compatible fixes, minor for backward-compatible features, and major for
breaking changes. Translation updates and additional UI languages, including required font glyph
coverage, are patch changes. Documentation-only or maintenance changes that do not need a release
can omit a changeset.

## Build and identity

`com.ecklf.luma` is the native app's ID and `luma` its executable. Root `appinfo.json` is the
package metadata source. It installs separately from the former web app `com.luma.launcher` and
prototypes `com.luma.launcher.native` and `com.luma.native`, all excluded from app inventory. Preferences are local JSON
per installation; browser local storage and preferences from other IDs are not migrated.

ARM builds must use the NDK's gnueabi soft-float calling convention and explicit sysroot, with
isolated pkg-config. Preserve the Cortex-A9/VFP Rust flags and `getauxval` compatibility.
The SDK's SDL has dummy video: use checksum-pinned SDL-webOS with standard SDL ABI and a real
webOS/Wayland backend. Do not use rust-sdl2's generic bundled SDL or ship host libraries. Native
packages use `Architecture: arm`, preserve executable mode and include licenses/checksums/feed.

## Runtime constraints

Keep input/rendering on the SDL thread and TV/HTTP work off it. Luna requests originate from the
native process, not `luna-send-pub -a` impersonation. Inventory failure must never substitute demo
data on TV. Explicit `--test-extra-apps` is a labeled manual preview applied only after successful
inventory reads, with separate preferences and no placeholder launch requests.

Pointer hover/down must not move a clicked control. Home favorites use one horizontal strip;
remote focus/reordering reveals the whole selected card. Apps Up/Down follows six-column grid
indices, including offscreen rows, so headers cannot steal mid-grid navigation. Back restores
setting subpage parents and supports SDL-webOS Back. OK finishes move mode without launching.

When adding or changing settings, implement the corresponding controls in the paired-device
web UI in the same change, including new settings categories such as Control Center. Update
the companion settings API, validation, translations and web controls together; do not treat
TV-only implementation as complete. Preserve intentional privacy/security exclusions (such as
pairing codes, device credentials and Guest Wi-Fi secrets) and document any TV-only exceptions.

Vector icon/logo assets are standalone SVGs compiled to `.lvec` at build time. Font outlines
are tessellated only as needed; text runs use bounded GPU caches, lazy CJK and no glyph bitmap
atlas. Text AA prefers MSAA of intact outlines, with a narrow fringe fallback; keep physical
origin/baseline snapping and logical 1920×1080 layout. Screenshots use a fixed 1920×1080 target.
Profiles count presentations; ordinary `--frames` is event-loop iterations.

Weather uses ureq/rustls, fixed Open-Meteo origins, bounded replies/timeouts, no proxy/redirects,
separate workers/cache and generation IDs. Cache Celsius and convert units without replacing it.
Only configured/enabled/visible Home starts forecasts. Shared translations are bundled locally.
Match the current native design without on-screen weather credits; attribution remains in docs.

## Assets

When adding, removing or renaming a UI language, update `Language::ALL`/picker ordering in
`src/i18n.rs`, bundled translations and required font coverage, `assets/homebrew-description.html`,
and language lists in `development.md`/`readme.md` in the same change. Keep language choices sorted
by displayed name and selection indices consistent. Update translation smoke navigation when ordering
changes. The Homebrew description must name every supported language; keep the
`homebrew_description_lists_every_supported_language` regression test exhaustive so a new enum
variant cannot silently leave release-facing metadata outdated. Do not edit generated feed files.
When adding or changing user-facing features, review `assets/homebrew-description.html` as well as
the README/development docs so the Homebrew listing reflects major capabilities (including uploaded
backgrounds and QR-managed webhook shortcuts), not just languages. Avoid claims for unverified TV
behavior or features not yet implemented.

SVG sources and fonts retain licenses in `assets/`. TV app artwork is resolved at runtime from
inventory/installed manifests by `src/app_artwork.rs`, with a native Rust `luma-helper` elevated
reader for jailed installations. Reads/decoding stay on its worker; GPU uploads stay on SDL.
Refresh invalidates cached results. No collected icon map or card-colour JSON is used or shipped.
Desktop previews use curated vectors and generic/category fallbacks. Do not add dumped TV images
or per-TV icon maps to the repository.
Do not replace vector logos with PNG exports.
Curated vectors use the exact app-ID allowlist in `src/branding.rs`, never title/substring matching.
Every logo in `assets/logos/` must have a desktop demo app. `pnpm test:brands` renders the full
gallery to `.build/brands-gallery.png`; source restoration via `pnpm assets:brands` is optional.

## CI and releases

`.github/workflows/ci.yml` is native-only: format/lint/workspace tests, asset generation and
mocked desktop rendering, SDK setup, ARM cross-build, actual IPK verification/checksum/feed,
artifacts and guarded publication. Keep existing published-version/draft/tag-commit checks.
`.github/workflows/changeset-status.yml` maintains an informational changeset status comment on
PRs, including forks, with semantic-version guidance for code changes. It skips the generated
version PR. Keep `changeset-status.yml` and `pr-test-ipk.yml` read-only. Only the default-branch
`pr-comments.yml` workflow writes comments. Its `workflow_run` job must never check out PR code,
download artifacts or post PR-supplied Markdown.
`.github/workflows/release-pr.yml` maintains the Changesets version PR and dispatches its CI
checks with the built-in token. Only a merged `changeset-release/main` PR with a version increase
can publish after the main-branch CI build passes. Ordinary PRs, other merges and manual CI runs
still build/check/package but do not publish. See `development.md#releases` for setup and retries.
Only create commits or PRs when explicitly requested. For PR descriptions follow the global
`commands/pr.md` format instructions.

## Pull requests and commits

Split distinct features into separate PRs rather than bundling unrelated features together.
This requirement does not apply when the PR author is `ecklf`, who may combine features in one PR.

Use Commitizen / Conventional Commits format for every PR title and commit subject:
`type(scope): description`, with an optional scope, for example `fix: pace animations without VSync`
or `docs(agents): clarify PR requirements`. Use an appropriate type such as `feat`, `fix`, `docs`,
`refactor`, `test`, `build`, `ci`, `perf`, `style`, or `chore`. Mark breaking changes with `!` after
the type or scope and include a `BREAKING CHANGE:` footer in the commit body.

## Documentation screenshots

The webOS Homebrew apps repository links directly to `docs/home.png`, `docs/apps.png`,
`docs/settings.png` and `docs/inputs.png` on `main`. Keep these images current when changing
the UI they depict, including layout, styling, navigation or default settings.

- Regenerate affected images with the actual native renderer using `pnpm screenshots`.
  Use `pnpm screenshots --only=home` (or `apps`, `settings`, `inputs`) for a targeted refresh.
  On headless Linux, run inside `nix develop` with `xvfb-run -a` and
  `LIBGL_ALWAYS_SOFTWARE=1`.
- Use the screenshot tool's isolated sample data and fixed capture settings. Do not substitute
  generated artwork or browser mockups for native captures.
- Inspect regenerated images for correct content, clipping and missing assets before committing
  them alongside the UI changes. Keep the 1920×1080 dimensions and existing paths so upstream
  screenshot URLs remain valid.
- These are desktop previews, not evidence of physical TV behavior. If a capture cannot be
  refreshed, disclose that limitation rather than claiming it is current.
