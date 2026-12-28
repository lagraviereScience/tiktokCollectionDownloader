#!/usr/bin/env bash
# Exit TikTok — Hardened Self-Hosted GitHub Actions Runner Installer
#
# Installs the official GitHub Actions runner under a dedicated unprivileged
# Linux system account (`actions-runner`) with:
#   - NO root execution
#   - NO sudo access
#   - NO membership in the `docker` group (deploys via local Portainer API only)
#   - NO access to operator home directories (ProtectHome=true)
#   - Systemd service hardening + automatic start on boot
#   - Zero inbound firewall ports (outbound HTTPS to GitHub + localhost:9999 only)
#
# Usage (from an operator shell with sudo):
#   RUNNER_REG_TOKEN="$(gh api -X POST /repos/lagraviereScience/tiktokCollectionDownloader/actions/runners/registration-token --jq .token)" \
#     sudo -E bash scripts/setup-self-hosted-runner.sh
#
# The temporary registration token is consumed in-memory and never written to
# logs or committed to Git.

set -euo pipefail

REPO_URL="https://github.com/lagraviereScience/tiktokCollectionDownloader"
RUNNER_VERSION="2.339.1"
RUNNER_SHA256="54f810059f43463d2caf9d57fec2fc04fab8f57fd207c6d77be57ff7f07ba11f"
RUNNER_TAR="actions-runner-linux-x64-${RUNNER_VERSION}.tar.gz"
RUNNER_URL="https://github.com/actions/runner/releases/download/v${RUNNER_VERSION}/${RUNNER_TAR}"
RUNNER_USER="actions-runner"
RUNNER_HOME="/var/lib/actions-runner"
RUNNER_DIR="/opt/actions-runner"
RUNNER_NAME="$(hostname -s)-exit-tiktok-deploy"
RUNNER_LABELS="exit-tiktok-deploy"

if [ "$(id -u)" -ne 0 ]; then
  echo "ERROR: Run this script with sudo so it can create '${RUNNER_USER}' and install the systemd service." >&2
  exit 1
fi

if [ -z "${RUNNER_REG_TOKEN:-}" ]; then
  echo "ERROR: RUNNER_REG_TOKEN is unset. Generate a short-lived token with:" >&2
  echo "  RUNNER_REG_TOKEN=\"\$(gh api -X POST /repos/lagraviereScience/tiktokCollectionDownloader/actions/runners/registration-token --jq .token)\" sudo -E bash $0" >&2
  exit 1
fi

echo "==> Creating dedicated unprivileged user '${RUNNER_USER}' (if missing)..."
if ! id "${RUNNER_USER}" >/dev/null 2>&1; then
  useradd --system \
    --create-home \
    --home-dir "${RUNNER_HOME}" \
    --shell /usr/sbin/nologin \
    --comment "GitHub Actions deploy runner for Exit TikTok" \
    "${RUNNER_USER}"
fi

# Verify least privilege: never in docker or sudo groups
for grp in docker sudo root wheel; do
  if id -nG "${RUNNER_USER}" | tr ' ' '\n' | grep -qx "${grp}"; then
    echo "ERROR: Security check failed: ${RUNNER_USER} must NOT be a member of group '${grp}'." >&2
    exit 1
  fi
done

echo "==> Preparing ${RUNNER_DIR}..."
install -d -m 0750 -o "${RUNNER_USER}" -g "${RUNNER_USER}" "${RUNNER_DIR}"
install -d -m 0750 -o "${RUNNER_USER}" -g "${RUNNER_USER}" "${RUNNER_HOME}"

TMPD="$(mktemp -d)"
trap 'rm -rf "${TMPD}"' EXIT

if [ -n "${RUNNER_TAR_LOCAL:-}" ] && [ -f "${RUNNER_TAR_LOCAL}" ]; then
  cp "${RUNNER_TAR_LOCAL}" "${TMPD}/${RUNNER_TAR}"
else
  echo "==> Downloading official GitHub Actions runner v${RUNNER_VERSION}..."
  curl -fsSL "${RUNNER_URL}" -o "${TMPD}/${RUNNER_TAR}"
fi

echo "==> Verifying SHA-256 checksum..."
echo "${RUNNER_SHA256}  ${TMPD}/${RUNNER_TAR}" | sha256sum -c -

echo "==> Extracting runner into ${RUNNER_DIR}..."
tar -xzf "${TMPD}/${RUNNER_TAR}" -C "${RUNNER_DIR}"
chown -R "${RUNNER_USER}:${RUNNER_USER}" "${RUNNER_DIR}"

echo "==> Registering runner '${RUNNER_NAME}' with label '${RUNNER_LABELS}'..."
su -s /bin/bash "${RUNNER_USER}" -c "cd '${RUNNER_DIR}' && ./config.sh \
  --url '${REPO_URL}' \
  --token '${RUNNER_REG_TOKEN}' \
  --name '${RUNNER_NAME}' \
  --labels '${RUNNER_LABELS}' \
  --work _work \
  --unattended \
  --replace"

unset RUNNER_REG_TOKEN

echo "==> Installing systemd service under '${RUNNER_USER}'..."
(cd "${RUNNER_DIR}" && ./svc.sh install "${RUNNER_USER}")

SVC_NAME="$(cat "${RUNNER_DIR}/.service")"
DROPIN_DIR="/etc/systemd/system/${SVC_NAME}.d"
install -d -m 0755 "${DROPIN_DIR}"
cat > "${DROPIN_DIR}/10-hardening.conf" <<EOF
[Service]
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictSUIDSGID=true
LockPersonality=true
CapabilityBoundingSet=
AmbientCapabilities=
UMask=0077
ReadWritePaths=${RUNNER_DIR} ${RUNNER_HOME}
EOF

echo "==> Reloading systemd and starting ${SVC_NAME}..."
systemctl daemon-reload
systemctl enable --now "${SVC_NAME}"
systemctl --no-pager --full status "${SVC_NAME}" | head -n 20

echo "==> Self-hosted runner installed and active!"
echo "Verify in GitHub with: gh api /repos/lagraviereScience/tiktokCollectionDownloader/actions/runners"
