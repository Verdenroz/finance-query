#!/bin/bash
# Extract changelog section for a specific version

set -e

VERSION=$1
CHANGELOG_FILE=${2:-CHANGELOG.md}

if [ -z "$VERSION" ]; then
    echo "Usage: $0 <version> [changelog_file]"
    echo "Example: $0 2.1.0"
    exit 1
fi

# Remove 'v' prefix if present
VERSION=${VERSION#v}

# GitHub rejects a release body over 125000 characters.
MAX_BODY_CHARS=120000

section() {
    awk "/## \[$VERSION\]/{found=1; next} found && /## \[/{exit} found" "$CHANGELOG_FILE"
}

without_api_surface() {
    awk '/^### .*API surface/{skip=1; next} skip && /^### /{skip=0} !skip'
}

# GitHub renders newlines in release bodies as hard breaks, so 80-column
# continuation lines come out jagged unless unwrapped.
unwrap() {
    awk '
  function trim(s) { sub(/^[[:space:]]+/, "", s); return s }
  /^```/ { if (buf != "") { print buf; buf = "" }; print; fence = !fence; next }
  fence { print; next }
  /^[[:space:]]*$/ { if (buf != "") { print buf; buf = "" }; print; next }
  /^(#{1,6} |\||[-*] |[0-9]+\. )/ { if (buf != "") { print buf }; buf = $0; next }
  { t = trim($0); buf = (buf == "" ? t : buf " " t) }
  END { if (buf != "") print buf }
'
}

BODY=$(section | unwrap)
if [ "${#BODY}" -gt "$MAX_BODY_CHARS" ]; then
    BODY=$(section | without_api_surface | unwrap)
    BODY="$BODY

The API surface diff is in [CHANGELOG.md](https://github.com/Verdenroz/finance-query/blob/v$VERSION/CHANGELOG.md)."
fi
printf '%s\n' "$BODY"

exit 0
