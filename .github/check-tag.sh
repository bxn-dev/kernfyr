#!/usr/bin/env bash
set -euo pipefail

# GitHub needs the full ref to resolve a signed tag to its commit.
commit=$(gh api "repos/$GITHUB_REPOSITORY/commits/refs/tags/$GITHUB_REF_NAME" --jq .sha)
if [[ "$commit" != "$GITHUB_SHA" ]]; then
    echo "Tag $GITHUB_REF_NAME no longer points to the tested commit." >&2
    exit 1
fi
