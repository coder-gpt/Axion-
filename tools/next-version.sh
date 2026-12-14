#!/usr/bin/env bash
# Usage: next-version.sh api/version FIRST
# Prints one patch above the version published on gh-pages, or FIRST if there is none.
set -euo pipefail
if git fetch -q --depth=1 origin gh-pages 2>/dev/null && json=$(git show "FETCH_HEAD:$1" 2>/dev/null); then
  current=$(printf '%s' "$json" | sed -n 's/.*"version":"\([0-9.]*\)".*/\1/p')
  [ -n "$current" ] || { echo "cannot read $1" >&2; exit 1; }
  echo "${current%.*}.$((${current##*.} + 1))"
else
  echo "$2"
fi
