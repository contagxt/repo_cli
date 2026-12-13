#!/usr/bin/env sh
set -eu

REPOSITORY="${REPO_REPOSITORY:-contagxt/repo_cli}"
VERSION="${1:-latest}"
INSTALL_DIR="${REPO_INSTALL_DIR:-$HOME/.local/bin}"
ASSET="repo-linux-x86_64"

case "$(uname -s)" in
  Linux) OS=linux ;;
  *)
    echo "repo: no release asset for $(uname -s) yet" >&2
    echo "repo: see https://github.com/${REPOSITORY}/releases" >&2
    exit 1
    ;;
esac

case "$(uname -m)" in
  x86_64|amd64) ARCH=x86_64 ;;
  *)
    echo "repo: no release asset for $(uname -m) yet" >&2
    echo "repo: see https://github.com/${REPOSITORY}/releases" >&2
    exit 1
    ;;
esac

if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/${REPOSITORY}/releases/latest/download/${ASSET}"
else
  URL="https://github.com/${REPOSITORY}/releases/download/${VERSION}/${ASSET}"
fi

TMP="$(mktemp)"
trap 'rm -f "$TMP"' EXIT

echo "Downloading ${URL}"
curl -fsSL "$URL" -o "$TMP"
chmod +x "$TMP"
mkdir -p "$INSTALL_DIR"
mv "$TMP" "${INSTALL_DIR}/repo"
trap - EXIT

echo "Installed ${INSTALL_DIR}/repo"
case ":$PATH:" in
  *":${INSTALL_DIR}:"*) ;;
  *) echo "Add ${INSTALL_DIR} to your PATH to use 'repo'." ;;
esac
