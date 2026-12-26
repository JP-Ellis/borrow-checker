#!/usr/bin/env bash
#
# Move the `deploy` branch forward to a commit whose image is published. The
# branch never moves backwards, so a commit older than it changes nothing.
#
# GH_TOKEN and GITHUB_REPOSITORY select the credentials and repository.
set -euo pipefail

if [[ $# -ne 1 || ! $1 =~ ^[0-9a-f]{40}$ ]]; then
  echo "usage: $0 <full commit hash>" >&2
  exit 2
fi
sha=$1
: "${GH_TOKEN:?}" "${GITHUB_REPOSITORY:?}"
repo="repos/$GITHUB_REPOSITORY"

# Only a 404 means the branch is missing. Any other failure must not lead to a
# write.
if ! error=$(gh api --silent "$repo/git/ref/heads/deploy" 2>&1); then
  if [[ $error != *"(HTTP 404)"* ]]; then
    echo "error: could not look up the deploy branch: $error" >&2
    exit 1
  fi
  gh api --silent --method POST "$repo/git/refs" \
    -f ref=refs/heads/deploy -f "sha=$sha"
  echo "created deploy at $sha"
  exit 0
fi

# The status describes `deploy` relative to the commit.
status=$(gh api "$repo/compare/$sha...deploy" --jq .status)
case $status in
behind)
  gh api --silent --method PATCH "$repo/git/refs/heads/deploy" \
    -f "sha=$sha" -F force=false
  echo "advanced deploy to $sha"
  ;;
ahead | identical)
  echo "a newer image is live, or this one already is: deploy stays put"
  ;;
diverged)
  echo "error: deploy and $sha have diverged" >&2
  exit 1
  ;;
*)
  echo "error: unexpected compare status '$status'" >&2
  exit 1
  ;;
esac
