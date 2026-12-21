#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 noesya
# SPDX-License-Identifier: EUPL-1.2
#
# Local release, from a Mac: build Aronde for every platform, assemble
# the beginner-oriented packages in dist/, then (with --publish)
# publish them as a Codeberg release.
#
#   scripts/release.sh             build, test, package into dist/
#   scripts/release.sh --publish   same, then publish v<version>
#
# Packages (names read by Aronde's automatic update, see src/update.rs):
#   - macOS Silicon and Intel: double-clickable DMG + bare-binary .tar.gz;
#   - Windows x86_64: ZIP with aronde.exe and "Install-Aronde.bat";
#   - Linux amd64 and arm64: .deb + bare-binary .tar.gz;
#   - checksums.txt (SHA-256 of every file).
#
# Prerequisites (checked below):
#   brew install rustup zig dpkg && rustup-init -y
#   cargo install --locked cargo-zigbuild
# Publication: a Codeberg token (scope write:repository) in
# CODEBERG_TOKEN, and the v<version> tag already pushed to origin.

set -euo pipefail

FORGE="https://codeberg.org"
REPO="noesya/aronde"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
PUBLISH=0

for arg in "$@"; do
  case "$arg" in
    --publish) PUBLISH=1 ;;
    -h|--help) sed -n '5,23p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $arg" >&2; exit 2 ;;
  esac
done

cd "$ROOT"

# ------------------------------------------------------------ toolchain
# rustup's cargo must win over Homebrew's (which has no extra targets).
export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:$PATH"

missing=()
for tool in rustup cargo zig cargo-zigbuild dpkg-deb hdiutil zip shasum curl python3; do
  command -v "$tool" >/dev/null 2>&1 || missing+=("$tool")
done
if [ ${#missing[@]} -gt 0 ]; then
  echo "Missing tools: ${missing[*]}" >&2
  echo "Install them with:" >&2
  echo "  brew install rustup zig dpkg && rustup-init -y" >&2
  echo "  cargo install --locked cargo-zigbuild" >&2
  exit 1
fi

V="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TAG="v$V"
echo "Aronde $V"

if [ "$PUBLISH" = 1 ]; then
  : "${CODEBERG_TOKEN:?CODEBERG_TOKEN is required to publish}"
  if ! git ls-remote --exit-code --tags origin "refs/tags/$TAG" >/dev/null; then
    echo "Tag $TAG is not on origin: create and push it first." >&2
    exit 1
  fi
  if [ "$(git rev-parse "$TAG^{commit}" 2>/dev/null)" != "$(git rev-parse HEAD)" ]; then
    echo "HEAD is not $TAG: check out the tag before publishing." >&2
    exit 1
  fi
  if [ -n "$(git status --porcelain)" ]; then
    echo "Uncommitted changes: publish from a clean tree." >&2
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

for entry in "${TARGETS[@]}"; do
  IFS='|' read -r name target builder <<<"$entry"
  echo "== $name ($target)"
  $builder --release --target "$target"
  # zigbuild's glibc suffix (.2.17) is not part of the output folder.
  out="target/${target%.2.17}/release"

  case "$name" in
    macos-*)
      dmg_name="macos-silicon"; [ "$name" = "macos-x86_64" ] && dmg_name="macos-intel"
      stage="$STAGING/$name"; mkdir -p "$stage"
      cp "$out/aronde" "$stage/aronde"
      cp installer/macos/Install-Aronde.command installer/macos/LISEZMOI.txt "$stage/"
      chmod +x "$stage/aronde" "$stage/Install-Aronde.command"
      hdiutil create -quiet -volname "Aronde" -srcfolder "$stage" \
        -ov -format UDZO "$DIST/aronde-v$V-$dmg_name.dmg"
      # Bare-binary archive, for the automatic update.
      tar -czf "$DIST/aronde-v$V-$name.tar.gz" -C "$out" aronde
      ;;
    linux-*)
      deb_arch="amd64"; [ "$name" = "linux-aarch64" ] && deb_arch="arm64"
      tar -czf "$DIST/aronde-v$V-$name.tar.gz" -C "$out" aronde
      pkg="$STAGING/$name"
      mkdir -p "$pkg/DEBIAN" "$pkg/usr/local/bin"
      cp "$out/aronde" "$pkg/usr/local/bin/aronde"
      chmod 755 "$pkg/usr/local/bin/aronde"
      cat >"$pkg/DEBIAN/control" <<EOF
Package: aronde
Version: $V
Section: utils
Priority: optional
Architecture: $deb_arch
Maintainer: noesya <aronde@noesya.coop>
Depends: curl, tar
Description: Install, configure and check sovereign AI tools
 Every installation is described by transparent recipes:
 check before acting, do only what is missing, back up every
 modified file, log every action, keep API keys in the
 system keychain.
EOF
      dpkg-deb --root-owner-group -Zgzip --build "$pkg" "$DIST/aronde-v$V-$name.deb" >/dev/null
      ;;
    windows-*)
      stage="$STAGING/$name"; mkdir -p "$stage"
      cp "$out/aronde.exe" installer/windows/Install-Aronde.bat installer/windows/LISEZMOI.txt "$stage/"
      # aronde.exe at the root: the automatic update downloads it too.
      (cd "$stage" && zip -q -X "$DIST/aronde-v$V-$name.zip" ./*)
      ;;
  esac
done

echo "== Checksums"
(cd "$DIST" && shasum -a 256 -- * >checksums.txt && cat checksums.txt)

if [ "$PUBLISH" = 0 ]; then
  echo
  echo "Packages ready in dist/. To publish: tag v$V, push it, then"
  echo "  CODEBERG_TOKEN=… scripts/release.sh --publish"
  exit 0
fi

# -------------------------------------------------------------- publish
echo "== Publication on $FORGE/$REPO"
NOTES=""
read -r -d '' NOTES <<EOF || true
Aronde $V

Installation, au choix :
- macOS (Silicone) : ouvrez le fichier aronde-v$V-macos-silicon.dmg, double-cliquez sur « Install-Aronde.command ».
- macOS (Intel) : idem avec aronde-v$V-macos-intel.dmg.
- Windows : dézippez aronde-v$V-windows-x86_64.zip, double-cliquez sur « Install-Aronde.bat », rouvrez une invite de commandes.
- Linux Debian/Ubuntu (amd64) : installez aronde-v$V-linux-x86_64.deb (double-clic, ou : sudo apt install ./aronde-v$V-linux-x86_64.deb).
- Linux (arm64) : installez aronde-v$V-linux-aarch64.deb.
- Déjà à l'aise en ligne de commande : les archives .tar.gz contiennent le binaire seul.

Les sommes SHA-256 de chaque fichier sont dans checksums.txt.

Premiers pas :
    aronde list
    aronde read code
    aronde install code

Au premier lancement, Aronde télécharge les cadres métiers
(codeberg.org/noesya/aronde-metiers). Aronde et ses cadres se mettent
ensuite à jour automatiquement au lancement (au plus une vérification
par jour, désactivable : ARONDE_NO_UPDATE=1).

Code sous licence EUPL-1.2, contenus sous licence CC BY-SA 4.0.
EOF

payload="$(TAG="$TAG" V="$V" NOTES="$NOTES" python3 -I -c '
import json, os
print(json.dumps({"tag_name": os.environ["TAG"], "name": "Aronde " + os.environ["V"],
                  "body": os.environ["NOTES"], "draft": False, "prerelease": False}))')"

api() { curl -fsS -H "Authorization: token $CODEBERG_TOKEN" "$@"; }

release_id="$(api -X POST -H "Content-Type: application/json" \
  --data "$payload" "$FORGE/api/v1/repos/$REPO/releases" |
  python3 -I -c 'import json, sys; print(json.load(sys.stdin)["id"])')"

for file in "$DIST"/*; do
  name="$(basename "$file")"
  echo "  ↑ $name"
  api -X POST -F "attachment=@$file" \
    "$FORGE/api/v1/repos/$REPO/releases/$release_id/assets?name=$name" >/dev/null
done

echo "Published: $FORGE/$REPO/releases/tag/$TAG"
