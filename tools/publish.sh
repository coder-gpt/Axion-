#!/usr/bin/env bash
# Usage: publish.sh DIR
# Lays DIR over what is on gh-pages, so each platform keeps the other's files, then pushes
# the result as one fresh commit so old builds don't pile up in history.
set -euo pipefail
new=$(cd "$1" && pwd)
url="https://x-access-token:$GH_TOKEN@github.com/$GITHUB_REPOSITORY.git"
work=$(mktemp -d)
cd "$work"
git init -q -b gh-pages
# Exit code 2 means there is no such branch yet. Any other failure must stop here, or the
# other platform's files would be lost.
found=0
git ls-remote --exit-code "$url" refs/heads/gh-pages >/dev/null || found=$?
if [ "$found" = 0 ]; then
  git fetch -q --depth=1 "$url" gh-pages
  git checkout -q FETCH_HEAD -- .
elif [ "$found" != 2 ]; then
  exit "$found"
fi
rm -f blend-rust.js blend-rust_bg.wasm # the old in-browser build
cp -a "$new/." .
touch .nojekyll
git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
git add -A
git commit -q -m "Publish from run $GITHUB_RUN_ID"
git push -f "$url" gh-pages
gh api -X POST "repos/$GITHUB_REPOSITORY/pages/builds" ||
  echo "::warning::Pages is not set to the gh-pages branch. Set it under Settings > Pages."
