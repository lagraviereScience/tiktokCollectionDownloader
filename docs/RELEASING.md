# Exit TikTok — CI/CD, Releases & Production Deployment

## 1. Architecture Overview

Exit TikTok uses GitHub Actions for continuous integration, Docker image building, container publication to GitHub Container Registry (GHCR), and versioned GitHub Releases.

| Workflow | Trigger | Purpose |
|---|---|---|
| `.github/workflows/ci.yml` | PRs to `main`, pushes to `main`, reusable `workflow_call` | Mandatory `rustfmt` & `clippy -D warnings`, Rust tests & build, Svelte/TS check & build, offline LocalApp purity checks, Compose/installer checks, native `linux/arm64` (`ubuntu-24.04-arm`) smoke test, `windows-latest` installer test, `linux/amd64` Docker smoke test, advisory Gitleaks/Trivy |
| `.github/workflows/release.yml` | Version tags `vX.Y.Z` (and `-alpha`/`-beta`/`-rc`), manual dispatch | Validates tag/version parity, runs full `ci.yml`, publishes `linux/amd64` image to GHCR, re-pulls & health-checks digest, generates SPDX SBOM & provenance attestation, creates GitHub Release with downloadable assets & `SHA256SUMS.txt` |
| `.github/workflows/deploy-production.yml` | Manual `workflow_dispatch` from `main` only | Protected deployment on dedicated self-hosted runner (`exit-tiktok-deploy`) behind GitHub `production` Environment approval + immutable digest verification + local Portainer API update + automatic rollback |
| `.github/dependabot.yml` | Weekly | Grouped minor/patch PRs for `cargo`, `npm` (`/frontend`), `github-actions`, and `docker`; tracked major migrations excluded pending dedicated Issues `#11`–`#13` |

See [SELF_HOSTED_RUNNER.md](SELF_HOSTED_RUNNER.md) for runner installation, systemd hardening, and production deployment operations.

All third-party GitHub Actions are pinned to immutable commit SHAs.

## 2. Authoritative Versioning

**`Cargo.toml` (`[package].version`) is the authoritative version source.**

- `frontend/package.json` (`version`) must match `Cargo.toml`.
- Git release tags (`vX.Y.Z`) must match `Cargo.toml` (`X.Y.Z`).
- `/api/health` exposes `"version": env!("CARGO_PKG_VERSION")` at runtime.
- Docker images receive OCI labels (`org.opencontainers.image.version`, `revision`, `created`) during build.
- `scripts/check-version-consistency.mjs` enforces parity in both CI and Release workflows.

Semantic versioning:
- **MAJOR**: Breaking changes (incompatible archive schema, DB format, or API contract).
- **MINOR**: Backward-compatible features (e.g., `0.15.1` → `0.16.0`).
- **PATCH**: Backward-compatible bug fixes or targeted configuration updates.

## 3. GHCR Image Name & Tagging

Normalized lowercase image path:

```text
ghcr.io/lagravierescience/tiktokcollectiondownloader
```

Published tags for a stable release tag `vX.Y.Z`:
- `X.Y.Z` (exact version)
- `X.Y` (major.minor)
- `latest` (stable releases only — never published from pre-releases or branches)
- `sha-<shortsha>` (exact Git commit)

Supported architectures:
- **`linux/amd64`** (`ubuntu-latest`): Built, smoke-tested natively, and published.
- **`linux/arm64`** (`ubuntu-24.04-arm`): Built, smoke-tested natively, and published in the same multi-arch GHCR manifest list.

## 4. How to Cut a Release

1. Bump the version in **both** `Cargo.toml` and `frontend/package.json`.
2. Update `compose.yaml`, `.env.example`, and `TAKEOVER.MD` if applicable.
3. Run local checks:
   ```bash
   node scripts/check-version-consistency.mjs
   node scripts/check-offline-viewer.mjs
   docker compose -f compose.yaml config --quiet
   docker compose -f docker-compose.example.yml config --quiet
   docker compose -f docker-compose.yml config --quiet
   bash -n scripts/install-linux.sh
   (cd frontend && npm ci && npm run check && npm run build)
   ```
4. Commit and push to `main`:
   ```bash
   git add -A
   git commit -m "chore(release): prepare vX.Y.Z"
   git push origin main
   ```
5. Create and push the annotated tag (triggers `.github/workflows/release.yml`):
   ```bash
   git tag -a vX.Y.Z -m "Exit TikTok vX.Y.Z"
   git push origin vX.Y.Z
   ```
6. Wait for the **Release** workflow to pass on GitHub Actions.
7. Verify the published GitHub Release assets, `SHA256SUMS.txt`, and GHCR package tags.

For pre-release testing without updating `latest`, tag e.g. `v0.16.0-rc.1`.

## 5. Supply-Chain Integrity & Verification

Each release attaches:
- `compose.yaml` — generic public Compose file pinned to the release version
- `env.example` — documented environment template (no leading dot so GitHub Releases preserves its exact filename; save locally as `.env.example` / `.env`)
- `install-linux.sh` / `install-windows.ps1` — Linux and Windows installation helpers
- `USER_GUIDE.md` / `RELEASING.md`
- `exit-tiktok-sbom.spdx.json` — SPDX JSON Software Bill of Materials generated from the published digest
- `RELEASE_METADATA.json` — version, tag, commit SHA, release date, image ref, digest, and architectures
- `SHA256SUMS.txt` — SHA-256 checksums for every release asset

Verify downloads locally:

```bash
sha256sum -c SHA256SUMS.txt
```

Build provenance attestation uses `actions/attest-build-provenance` (soft-failed on private repositories without attestation entitlements; fully enforced on public repositories or supported GitHub plans).

## 6. Repository, GHCR & GitHub CLI Status

- **Repository visibility:** `PUBLIC` (`https://github.com/lagraviereScience/tiktokCollectionDownloader`)
- **GHCR package visibility:** `public` (`ghcr.io/lagravierescience/tiktokcollectiondownloader`) — anonymous `docker pull` verified without authentication.
- **GitHub CLI (`gh`):** Official `gh v2.108.0` installed at `~/.local/bin/gh` (SHA-256 verified against `checksums.txt`), authenticated as `lagraviereScience` via OAuth device flow (`--git-protocol ssh --skip-ssh-key --scopes write:packages,read:packages,workflow`). Git transport uses the existing SSH key (`SHA256:Er0nv5YoNUmzG/XK0fETQXgbQjY8hvIhehfrczYYios`).
- **Common commands:** `gh run list`, `gh run view <id>`, `gh release list`, `gh release view <tag>`, `gh api /user/packages/container/tiktokcollectiondownloader`.
- **Production Environment (optional automated deploy):** Create **Settings → Environments → `production`**, add required reviewers, and configure these environment secrets:
   - `PORTAINER_URL` (must be reachable from the runner — e.g., via VPN or self-hosted runner; `http://localhost:9999` is not reachable from GitHub-hosted runners)
   - `PORTAINER_API_TOKEN`
   - `PORTAINER_ENDPOINT_ID` (currently `6`)
   - `PORTAINER_STACK_ID` (currently `211`)
   - `PORTAINER_EXPECTED_STACK_NAME` (currently `media_tiktok_exittiktok`)
   - `PRODUCTION_HEALTH_URL` (`https://tiktok.kouskous.stream/api/health`)

## 7. Production Deployment & Rollback

The production Portainer stack `media_tiktok_exittiktok` (ID `211`) currently uses locally built images (`pull_policy: never`). Until the runner/network path and GHCR pull access are configured, deploy releases manually on the server by updating the image tag (keeping `prune=false` and preserving `/home/mrjay/Desktop/apps/tiktokCollectionDownloader:/data`).

**Rollback procedure:**
1. Point the Portainer stack image tag back to the previous retained image (e.g., `exit-tiktok:0.15.1` locally or `ghcr.io/lagravierescience/tiktokcollectiondownloader:0.15.1`).
2. Redeploy with `prune=false`.
3. Verify `https://tiktok.kouskous.stream/api/health` returns `HTTP 200` with `"database": true`.
