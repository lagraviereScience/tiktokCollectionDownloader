# Exit TikTok — Self-Hosted Runner & Production Deployment

## 1. Architecture

Ordinary CI, Docker builds, GHCR publication, and GitHub Releases run strictly on **GitHub-hosted runners**. Only approved production deployments execute on the **self-hosted Linux runner** installed on the production server, communicating locally with Portainer at `http://localhost:9999` (Portainer is never exposed publicly).

```text
Push / PR -> GitHub-hosted CI (Rust, Frontend, Windows, Docker, Security)
Tag vX.Y.Z -> GitHub-hosted Release -> GHCR image (immutable digest) + GitHub Release
Manual dispatch (main) -> verify-release (GitHub-hosted) -> `production` approval gate
  -> self-hosted runner (`exit-tiktok-deploy`) -> local Portainer API -> stack 211
  -> /api/health + version check (auto-rollback to previous Compose on failure)
```

## 2. Runner Installation (Debian/Ubuntu x86_64)

Run the audited installer script with `sudo` (required only once to create the unprivileged user, `/opt/actions-runner/`, and systemd service):

```bash
RUNNER_REG_TOKEN="$(gh api -X POST /repos/lagraviereScience/tiktokCollectionDownloader/actions/runners/registration-token --jq .token)" \
  sudo -E bash scripts/setup-self-hosted-runner.sh
```

What the script configures:
- Official GitHub Actions runner `v2.339.1` (SHA-256 verified: `54f810059f43463d2caf9d57fec2fc04fab8f57fd207c6d77be57ff7f07ba11f`).
- Dedicated system user **`actions-runner`** (`/usr/sbin/nologin`, **no** sudo, **no** `docker` group membership, **no** access to operator home directories).
- Installed under `/opt/actions-runner/` (`0750`, owned by `actions-runner:actions-runner`).
- Dedicated label: **`exit-tiktok-deploy`**.
- Systemd service auto-started on boot with hardening drop-in:
  `NoNewPrivileges=true`, `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`, `ProtectKernelTunables=true`, `ProtectKernelModules=true`, `ProtectControlGroups=true`, `RestrictSUIDSGID=true`, `LockPersonality=true`, `CapabilityBoundingSet=`, `AmbientCapabilities=`, `UMask=0077`.
- **Zero inbound ports** (outbound HTTPS to GitHub + localhost `127.0.0.1:9999` only).

## 3. GitHub Environment & Secrets

GitHub Environment **`production`** is configured with:
- **Required reviewer:** `lagraviereScience` (`prevent_self_review: false` for solo-maintainer approval).
- **Deployment branch policy:** `main` only.
- **Secret (never stored in Git or logs):** `PORTAINER_API_TOKEN`
- **Non-secret environment variables:**
  - `PORTAINER_URL` (`http://localhost:9999`)
  - `PORTAINER_ENDPOINT_ID` (`6`)
  - `PORTAINER_STACK_ID` (`211`)
  - `PORTAINER_EXPECTED_STACK_NAME` (`media_tiktok_exittiktok`)
  - `PRODUCTION_HEALTH_URL` (`https://tiktok.kouskous.stream/api/health`)

## 4. Security Boundaries

Because the repository is **public**, the self-hosted runner is a high-value asset:
- **Never** reference `self-hosted` or `exit-tiktok-deploy` in `ci.yml`, `release.yml`, `pull_request`, `pull_request_target`, or Dependabot jobs.
- `deploy-production.yml` runs ONLY on explicit `workflow_dispatch` from `main`, verifies the release commit is an ancestor of `main`, verifies the immutable GHCR digest, and requires `production` Environment approval.
- **Portainer RBAC note:** The current Portainer instance (`2.45.4`) has a single admin user (`admin`). A dedicated stack-scoped Portainer service account with access limited to `media_tiktok_exittiktok` is recommended as a follow-up hardening step (Team/ResourceControl assignment).

## 5. Deploying & Rolling Back

1. Ensure the target stable release tag (e.g., `v0.16.2`) exists and is green.
2. Trigger deployment:
   ```bash
   gh workflow run deploy-production.yml --ref main -f version=0.16.2 -f pull_image=true
   ```
3. Approve the pending deployment in **GitHub → Actions → Deploy Production → Review deployments**.
4. The runner updates **only** the `image:` line (and `pull_policy: always` when pulling from GHCR) on existing stack `211` with `prune=false`, preserving all volumes, env vars, networks, and Traefik labels.
5. If `/api/health` fails to report `status: "ok"`, `database: true`, and the expected `version`, the workflow **automatically restores the exact previous `StackFileContent`**, verifies health, and exits non-zero.

## 6. Runner Maintenance & Troubleshooting

```bash
# Status / logs
sudo systemctl status 'actions.runner.lagraviereScience-tiktokCollectionDownloader.*'
sudo journalctl -u 'actions.runner.lagraviereScience-tiktokCollectionDownloader.*' -n 100

# Verify registration in GitHub
gh api /repos/lagraviereScience/tiktokCollectionDownloader/actions/runners

# Restart runner
sudo systemctl restart 'actions.runner.lagraviereScience-tiktokCollectionDownloader.*'
```

GitHub Actions runners automatically self-update when compatible updates are released. Never print or commit tokens under `/opt/actions-runner/.credentials*`.
