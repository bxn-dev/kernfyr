#!/usr/bin/env bash
set -euo pipefail

export GITHUB_REPOSITORY=example/kernfyr GITHUB_REF_NAME=v1.2.3
gh() {
    [[ "$*" == "api repos/example/kernfyr/commits/refs/tags/v1.2.3 --jq .sha" ]] || return 1
    echo tested-commit
}
export -f gh

GITHUB_SHA=tested-commit bash .github/check-tag.sh
if GITHUB_SHA=other-commit bash .github/check-tag.sh 2>/dev/null; then
    echo "Accepted a tag pointing to a different commit." >&2
    exit 1
fi
