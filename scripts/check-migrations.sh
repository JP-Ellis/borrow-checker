#!/usr/bin/env bash
#
# Fail when a migration that exists at the merge base of <base-rev> and HEAD has
# been modified, deleted or renamed.
set -euo pipefail

if [[ $# -ne 1 || -z $1 ]]; then
  echo "usage: $0 <base-rev>" >&2
  exit 2
fi

# `:(top)` anchors the pathspec to the repository root. A relative pathspec
# matches nothing from a subdirectory, which would pass the check.
changed=$(git diff --name-only --no-renames --diff-filter=MDT "$1...HEAD" -- \
  ':(top)crates/bc-core/migrations/*.sql')

if [[ -n $changed ]]; then
  {
    echo "error: merged migrations were modified, deleted or renamed:"
    while IFS= read -r file; do
      echo "  $file"
    done <<<"$changed"
    echo "Restore each file and put the change in a new migration."
    echo "See crates/bc-core/migrations/README.md."
  } >&2
  exit 1
fi
