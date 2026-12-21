#!/bin/sh
# SPDX-FileCopyrightText: 2026 noesya
# SPDX-License-Identifier: EUPL-1.2
#
# Aronde — install (double-click).
# Copies the binary into ~/.local/bin (created if missing) and adds
# that folder to the shell's PATH. Nothing is written anywhere else.

set -e
SOURCE="$(cd "$(dirname "$0")" && pwd)"
DESTINATION="$HOME/.local/bin"

mkdir -p "$DESTINATION"
cp "$SOURCE/aronde" "$DESTINATION/aronde"
chmod +x "$DESTINATION/aronde"

# Add ~/.local/bin to the PATH if it is not there yet, for zsh
# (.zshenv) and bash (.profile).
case ":$PATH:" in
  *":$DESTINATION:"*) ;;
  *)
    for FILE in "$HOME/.zshenv" "$HOME/.profile"; do
      touch "$FILE"
      if ! grep -qF '.local/bin' "$FILE" 2>/dev/null; then
        printf '\n# Aronde\nexport PATH="$HOME/.local/bin:$PATH"\n' >> "$FILE"
      fi
    done
    ;;
esac

echo ""
echo "  Aronde is installed: $DESTINATION/aronde"
echo "  Open a new Terminal window, then type:"
echo "      aronde list"
echo ""
printf "  Press Enter to close… "
read _
