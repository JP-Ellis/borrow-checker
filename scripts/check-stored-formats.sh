#!/usr/bin/env bash
#
# Fail when a change since the merge base of <base-rev> and HEAD breaks a stored
# format that exists there. Migrations and `.json` fixtures never change.
# `.jsonl` fixtures only gain lines at the end.
set -euo pipefail

if [[ $# -ne 1 || -z $1 ]]; then
  echo "usage: $0 <base-rev>" >&2
  exit 2
fi

# `:(top)` anchors each pathspec to the repository root. A relative pathspec
# matches nothing from a subdirectory, which would pass the check.
changed=$(git diff --name-only --no-renames --diff-filter=MDT "$1...HEAD" -- \
  ':(top)crates/bc-core/migrations/*.sql' \
  ':(top)crates/bc-core/src/fixtures/*-v*.json' \
  ':(top)crates/bc-core/src/fixtures/*-v*.jsonl')
base=$(git merge-base "$1" HEAD)

# Succeeds when <file> still starts with every line it had at the merge base.
# Command substitution drops trailing newlines, so a last line without one
# compares equal.
only_appended() {
  local before after
  before=$(git show "$base:$1") || return 1
  after=$(git show "HEAD:$1" 2>/dev/null) || return 1
  [[ -z $before || $after == "$before" || $after == "$before"$'\n'* ]]
}

broken=()
while IFS= read -r file; do
  if [[ -z $file ]] || { [[ $file == *.jsonl ]] && only_appended "$file"; }; then
    continue
  fi
  broken+=("$file")
done <<<"$changed"

if [[ ${#broken[@]} -gt 0 ]]; then
  {
    printf 'error: %s: stored format modified, deleted or renamed\n' "${broken[@]}"
    echo "Restore each file. Put a schema change in a new migration, and a new"
    echo "field or value in a line appended to a .jsonl fixture or in a new .json"
    echo "fixture. See crates/bc-core/migrations/README.md."
  } >&2
  exit 1
fi
