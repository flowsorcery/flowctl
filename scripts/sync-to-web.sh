#!/usr/bin/env bash
# Fetch a published flowctl release (all platforms + SHA256SUMS.txt + VERSION)
# from GitHub Releases, verify every SHA-256 checksum, and atomically stage the
# files into the fls-web downloads directory so flowsorcery.com serves them directly.
#
# Usage:
#   ./scripts/sync-to-web.sh [dest_dir] [tag]
# Examples:
#   ./scripts/sync-to-web.sh /opt/fls-web/downloads/flowctl
#   ./scripts/sync-to-web.sh ../website/static/downloads/flowctl v0.1.0
set -euo pipefail

DEST_DIR="${1:-/opt/fls-web/downloads/flowctl}"
TAG="${2:-latest}"
REPO="${FLS_FLOWCTL_GITHUB_REPO:-flowsorcery/flowctl}"

if [ "$TAG" = "latest" ]; then
    BASE_URL="https://github.com/${REPO}/releases/latest/download"
else
    BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
fi

ARCHIVES=(
    "flowctl-linux-x86_64.tar.gz"
    "flowctl-linux-aarch64.tar.gz"
    "flowctl-macos-aarch64.tar.gz"
    "flowctl-macos-x86_64.tar.gz"
    "flowctl-windows-x86_64.zip"
)

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading flowctl (${TAG}) from ${BASE_URL}..."
curl -fsSL "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt"
curl -fsSL "${BASE_URL}/VERSION" -o "${TMP_DIR}/VERSION" || printf '%s\n' "$TAG" > "${TMP_DIR}/VERSION"

for archive in "${ARCHIVES[@]}"; do
    echo "  -> ${archive}"
    curl -fsSL "${BASE_URL}/${archive}" -o "${TMP_DIR}/${archive}"
done

echo "Verifying SHA-256 checksums..."
(cd "$TMP_DIR" && sha256sum -c SHA256SUMS.txt)

mkdir -p "$DEST_DIR"
for file in "${ARCHIVES[@]}" SHA256SUMS.txt VERSION; do
    install -m 0644 "${TMP_DIR}/${file}" "${DEST_DIR}/${file}.tmp"
    mv -f "${DEST_DIR}/${file}.tmp" "${DEST_DIR}/${file}"
done

echo "Staged flowctl $(cat "${DEST_DIR}/VERSION") into ${DEST_DIR}."
