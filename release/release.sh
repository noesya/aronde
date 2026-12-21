#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 noesya
# SPDX-License-Identifier: EUPL-1.2
#
# Local release, from a Mac: build Aronde for every platform, assemble
# the beginner-oriented packages in release/dist/, then (with --publish)
# publish them as a GitHub release (repository in src/forge.rs).
#
#   release/release.sh             build, test, package into release/dist/
#   release/release.sh --publish   same, then publish v<version>
#
# Packages (names read by Aronde's automatic update, see src/update.rs):
#   - macOS Silicon and Intel: DMG with Aronde.app (icon, drag into
#     Applications) + bare-binary .tar.gz;
#   - Windows x86_64: ZIP with aronde.exe, its icon and
#     "Installer-Aronde.bat" (Start menu and Desktop shortcuts);
#   - Linux amd64 and arm64: .deb (menu entry and icon) + bare-binary
#     .tar.gz;
#   - checksums.txt (SHA-256 of every file).
#
# Prerequisites (checked below):
#   brew install rustup zig dpkg gh && rustup-init -y
#   cargo install --locked cargo-zigbuild
# Publication: GitHub CLI signed in (gh auth login), a clean tree and
# HEAD already pushed to origin/main. The v<version> tag is created on
# HEAD and pushed by the script if it does not exist yet; an existing
# tag must point to HEAD.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# One address for the app and this script: src/forge.rs.
FORGE="$(sed -n 's/^pub const URL: &str = "\(.*\)";/\1/p' "$ROOT/src/forge.rs")"
REPO="$(sed -n 's/^pub const APP: &str = "\(.*\)";/\1/p' "$ROOT/src/forge.rs")"
FRAMEWORKS="$(sed -n 's/^pub const FRAMEWORKS: &str = "\(.*\)";/\1/p' "$ROOT/src/forge.rs")"
DIST="$ROOT/release/dist"
# Release builds stay inside release/ too (development builds: target/).
export CARGO_TARGET_DIR="$ROOT/release/target"
PUBLISH=0

for arg in "$@"; do
  case "$arg" in
    --publish) PUBLISH=1 ;;
    -h|--help) sed -n '5,26p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $arg" >&2; exit 2 ;;
  esac
done

cd "$ROOT"

# ------------------------------------------------------------ toolchain
# rustup's cargo must win over Homebrew's (which has no extra targets).
export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:$PATH"

missing=()
for tool in rustup cargo zig cargo-zigbuild dpkg-deb hdiutil sips iconutil codesign zip shasum curl python3; do
  command -v "$tool" >/dev/null 2>&1 || missing+=("$tool")
done
if [ ${#missing[@]} -gt 0 ]; then
  echo "Missing tools: ${missing[*]}" >&2
  echo "Install them with:" >&2
  echo "  brew install rustup zig dpkg gh && rustup-init -y" >&2
  echo "  cargo install --locked cargo-zigbuild" >&2
  exit 1
fi

V="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TAG="v$V"
echo "Aronde $V"

if [ "$PUBLISH" = 1 ]; then
  if ! command -v gh >/dev/null 2>&1 || ! gh auth status >/dev/null 2>&1; then
    echo "GitHub CLI missing or signed out: brew install gh && gh auth login" >&2
    exit 1
  fi
  if [ -n "$(git status --porcelain)" ]; then
    echo "Uncommitted changes: commit them, then publish from a clean tree." >&2
    exit 1
  fi
  git fetch --quiet origin main --tags
  if ! git merge-base --is-ancestor HEAD origin/main; then
    echo "HEAD is not on origin/main: push your commits first (git push)." >&2
    exit 1
  fi
  # The tag: reused if it points to HEAD, created after the build otherwise.
  REMOTE_TAG="$(git ls-remote --tags origin "refs/tags/$TAG^{}" "refs/tags/$TAG" | awk '{print $1}' | tail -1)"
  LOCAL_TAG="$(git rev-parse -q --verify "$TAG^{commit}" || true)"
  for existing in "$REMOTE_TAG" "$LOCAL_TAG"; do
    if [ -n "$existing" ] && [ "$existing" != "$(git rev-parse HEAD)" ]; then
      echo "Tag $TAG already exists on another commit: raise the version in Cargo.toml." >&2
      exit 1
    fi
  done
  if gh release view "$TAG" --repo "$REPO" >/dev/null 2>&1; then
    echo "Release $TAG already published: raise the version in Cargo.toml." >&2
    exit 1
  fi
fi

# ---------------------------------------------------------------- build
# name | target | builder
TARGETS=(
  "macos-aarch64|aarch64-apple-darwin|cargo build"
  "macos-x86_64|x86_64-apple-darwin|cargo build"
  "linux-x86_64|x86_64-unknown-linux-gnu.2.17|cargo zigbuild"
  "linux-aarch64|aarch64-unknown-linux-gnu.2.17|cargo zigbuild"
  "windows-x86_64|x86_64-pc-windows-gnu|cargo zigbuild"
)

rustup target add aarch64-apple-darwin x86_64-apple-darwin \
  x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-pc-windows-gnu

echo "== Tests (native)"
cargo test --release

rm -rf "$DIST"
mkdir -p "$DIST"
STAGING="$(mktemp -d)"
trap 'rm -rf "$STAGING"' EXIT

# Icons for Windows (.ico, PNG inside) and Linux (256 px PNG).
sips -z 256 256 release/assets/icone-app.png --out "$STAGING/icon-256.png" >/dev/null
python3 -I - "$STAGING/icon-256.png" "$STAGING/aronde.ico" <<'PY'
import struct, sys
png = open(sys.argv[1], "rb").read()
header = struct.pack("<HHH", 0, 1, 1)
entry = struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png), 6 + 16)
open(sys.argv[2], "wb").write(header + entry + png)
PY

for entry in "${TARGETS[@]}"; do
  IFS='|' read -r name target builder <<<"$entry"
  echo "== $name ($target)"
  $builder --release --target "$target"
  # zigbuild's glibc suffix (.2.17) is not part of the output folder.
  out="$CARGO_TARGET_DIR/${target%.2.17}/release"

  case "$name" in
    macos-*)
      dmg_name="macos-silicon"; [ "$name" = "macos-x86_64" ] && dmg_name="macos-intel"
      release/platforms/macos/package.sh "$out/aronde" "$V" "$DIST/aronde-v$V-$dmg_name.dmg"
      # Bare-binary archive, for the automatic update.
      tar -czf "$DIST/aronde-v$V-$name.tar.gz" -C "$out" aronde
      ;;
    linux-*)
      deb_arch="amd64"; [ "$name" = "linux-aarch64" ] && deb_arch="arm64"
      tar -czf "$DIST/aronde-v$V-$name.tar.gz" -C "$out" aronde
      pkg="$STAGING/$name"
      mkdir -p "$pkg/DEBIAN" "$pkg/usr/bin" "$pkg/usr/share/applications" \
        "$pkg/usr/share/icons/hicolor/256x256/apps"
      cp "$out/aronde" "$pkg/usr/bin/aronde"
      chmod 755 "$pkg/usr/bin/aronde"
      grep -v '^#' release/platforms/linux/aronde.desktop >"$pkg/usr/share/applications/aronde.desktop"
      cp "$STAGING/icon-256.png" "$pkg/usr/share/icons/hicolor/256x256/apps/aronde.png"
      cat >"$pkg/DEBIAN/control" <<EOF
Package: aronde
Version: $V
Section: utils
Priority: optional
Architecture: $deb_arch
Maintainer: noesya <aronde@noesya.coop>
Depends: curl, tar
Recommends: libsecret-tools, libxkbcommon-x11-0, libvulkan1, libgl1
Description: Sovereign AI tools, business by business
 An app for beginners: it installs and configures AI tools,
 local first, step by step, each step explained before acting.
 Check before acting, do only what is missing, back up every
 modified file, log every action, keep API keys in the
 system keychain.
EOF
      dpkg-deb --root-owner-group -Zgzip --build "$pkg" "$DIST/aronde-v$V-$name.deb" >/dev/null
      ;;
    windows-*)
      stage="$STAGING/$name"; mkdir -p "$stage"
      cp "$out/aronde.exe" "$STAGING/aronde.ico" release/platforms/windows/Installer-Aronde.bat \
        release/platforms/windows/LISEZMOI.txt "$stage/"
      # aronde.exe at the root: the automatic update downloads it too.
      (cd "$stage" && zip -q -X "$DIST/aronde-v$V-$name.zip" ./*)
      ;;
  esac
done

echo "== Checksums"
(cd "$DIST" && shasum -a 256 -- * >checksums.txt && cat checksums.txt)

if [ "$PUBLISH" = 0 ]; then
  echo
  echo "Packages ready in release/dist/. To publish v$V (tag created and pushed):"
  echo "  release/release.sh --publish"
  exit 0
fi

# -------------------------------------------------------------- publish
echo "== Publication on $FORGE/$REPO"
if [ -z "$LOCAL_TAG" ]; then
  git tag -a "$TAG" -m "Aronde $V"
  echo "Tag $TAG created on $(git rev-parse --short HEAD)"
fi
if [ -z "$REMOTE_TAG" ]; then
  git push origin "refs/tags/$TAG"
fi
NOTES=""
read -r -d '' NOTES <<EOF || true
Aronde $V

Installation :
- macOS (puce Apple) : ouvrez aronde-v$V-macos-silicon.dmg et glissez Aronde dans Applications.
- macOS (Intel) : idem avec aronde-v$V-macos-intel.dmg.
- Windows : dézippez aronde-v$V-windows-x86_64.zip et double-cliquez sur « Installer-Aronde.bat ». Aronde apparaît dans le menu Démarrer et sur le Bureau.
- Linux Debian/Ubuntu : installez aronde-v$V-linux-x86_64.deb (ou linux-aarch64 sur ARM) d'un double-clic. Aronde apparaît dans le menu des applications.
- Pour la ligne de commande seule : les archives .tar.gz contiennent le programme seul (« aronde help »).

L'app n'est pas encore signée par Apple ni par Microsoft : au premier lancement, macOS demande de confirmer dans Réglages Système → Confidentialité et sécurité, Windows derrière « Informations complémentaires ».

Les sommes SHA-256 de chaque fichier sont dans checksums.txt.

Au premier lancement, Aronde télécharge les métiers ($FORGE/$FRAMEWORKS). Ensuite, Aronde se met à jour tout seul au lancement (une fois par jour au plus), et ses métiers à chaque ouverture.

Code sous licence EUPL-1.2, contenus sous licence CC BY-SA 4.0.
EOF

gh release create "$TAG" "$DIST"/* \
  --repo "$REPO" --verify-tag --title "Aronde $V" --notes "$NOTES"

echo "Published: $FORGE/$REPO/releases/tag/$TAG"
