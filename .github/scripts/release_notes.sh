#!/usr/bin/env bash
# Release notes for version $1 (e.g. 0.6.5): its CHANGELOG.md section, the standard
# download / support lines, and the SHA-256 of the files given after the version.
set -euo pipefail
ver="$1"; shift
section=$(awk -v v="$ver" '
  $0 ~ "^## " v "( |$)" { on = 1; next }
  on && /^## / { exit }
  on { print }' CHANGELOG.md)
if [ -z "$(echo "$section" | tr -d '[:space:]')" ]; then
  echo "No CHANGELOG.md section for $ver" >&2
  exit 1
fi
echo "$section" | sed -e '/./,$!d'
cat <<'TXT'

**Download `DCS-Display-Mapper.exe`** below: a single portable file, no installer, no admin rights. No network access, no telemetry. The user manual (FR/EN) is built into the app (Help menu) and attached as PDF.

Windows may show a SmartScreen warning on first launch (the exe is not signed yet): *More info* → *Run anyway*.

Help, bugs, ideas: [Discord "Cross-Tell Sim Companion"](https://discord.gg/DM8kzF3gJE) · Support the project: [Ko-fi](https://ko-fi.com/fabianfuchs)

### SHA-256
```
TXT
sha256sum "$@" | sed 's#  .*/#  #'
echo '```'
