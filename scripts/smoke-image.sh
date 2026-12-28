#!/usr/bin/env bash
#
# Check that a server image serves the web app, loads the importer plugins and
# runs the CLI on a throwaway ledger.
#
# The container runs as the caller's uid with a read-only root filesystem.
# CONTAINER_ENGINE selects `podman` (default) or `docker`.
set -euo pipefail

if [[ $# -ne 1 || -z $1 ]]; then
  echo "usage: $0 <image>" >&2
  exit 2
fi
image=$1

engine=${CONTAINER_ENGINE:-podman}
case $engine in
docker | podman) ;;
*)
  echo "error: CONTAINER_ENGINE must be docker or podman, not '$engine'" >&2
  exit 2
  ;;
esac

# Rootless podman needs two settings that match docker's behaviour. It maps the
# caller to root unless told to keep the uid, which would leave the mounted
# directory unwritable. Its network is named because a containers.conf may
# default to none, which drops the published port.
rootless=()
if [[ $engine == podman && $(id -u) -ne 0 ]]; then
  rootless=(--userns=keep-id --network=pasta)
fi

readonly home=/var/lib/borrow-checker
container="borrow-checker-smoke-$$-$RANDOM"
state=$(mktemp -d)

cleanup() {
  status=$?
  trap '' INT TERM
  if [[ $status -ne 0 ]] && "$engine" container inspect "$container" >/dev/null 2>&1; then
    echo "--- container log ---" >&2
    "$engine" logs "$container" >&2 || true
  fi
  "$engine" rm --force "$container" >/dev/null 2>&1 || true
  rm -rf "$state"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
  echo "error: $*" >&2
  exit 1
}

mkdir "$state/data" "$state/config" "$state/documents" "$state/work"

"$engine" run --detach --name "$container" --pull=never \
  --read-only --tmpfs /tmp \
  --user "$(id -u):$(id -g)" "${rootless[@]}" \
  --volume "$state:$home" \
  --env BC_SERVER__BIND=0.0.0.0:7171 \
  --publish 127.0.0.1::7171 \
  "$image" >/dev/null

# MARK: Web app

deadline=$((SECONDS + 30))
while true; do
  running=$("$engine" inspect --format '{{.State.Running}}' "$container")
  [[ $running == true ]] || fail "the container exited during startup"
  address=$("$engine" port "$container" 7171/tcp | head -n 1) || address=
  # The published port can accept a connection before the server listens, so
  # any transport error is retried.
  if [[ -n $address ]] &&
    status=$(curl --silent --max-time 5 --output "$state/index.html" \
      --write-out '%{http_code}' "http://$address/"); then
    break
  fi
  ((SECONDS < deadline)) || fail "no response to GET / within 30 s"
  sleep 0.2
done
[[ $status == 200 ]] || fail "GET / returned $status: $(head -c 200 "$state/index.html")"
grep -q '<html' "$state/index.html" || fail "GET / did not return an HTML page"

# Each file is named after a content hash. The page names its scripts, and one
# of those names the WASM module.
scripts=$(grep -oE '/_app/immutable/[^"]+\.js' "$state/index.html" | sort -u) ||
  fail "GET / names no script under /_app/immutable/"
for script in $scripts; do
  curl --fail --silent --show-error --max-time 30 \
    "http://$address$script" >>"$state/scripts.js" || fail "GET $script failed"
done
module=$(grep -oE 'bc_wasm_bg\.[A-Za-z0-9_-]+\.wasm' "$state/scripts.js" | head -n 1) ||
  fail "no script on the page names the WASM module"
curl --fail --silent --show-error --max-time 30 --output /dev/null \
  "http://$address/_app/immutable/assets/$module" || fail "GET $module failed"

status=$(curl --silent --max-time 5 --output /dev/null --write-out '%{http_code}' \
  "http://$address/_app/immutable/chunks/missing.js")
[[ $status == 404 ]] || fail "a missing chunk returned $status"

# The label of the /__test pages' own navigation.
if "$engine" exec "$container" grep -q 'QA navigation' /usr/local/bin/borrow-checker; then
  fail "the image holds the /__test QA pages"
fi

# MARK: Plugins

plugins=$(curl --silent --show-error --fail-with-body --max-time 30 \
  --header 'Content-Type: application/json' --data '{}' \
  "http://$address/rpc/list_plugins") || fail "list_plugins failed: ${plugins:-}"
for name in beancount csv ledger ofx; do
  [[ $plugins == *"\"name\":\"$name\""* ]] || fail "plugin '$name' is not loaded: $plugins"
done

# MARK: CLI

"$engine" exec --workdir "$home/work" "$container" borrow-checker account list ||
  fail "borrow-checker account list failed"

[[ -f $state/data/borrow-checker/db.sqlite ]] ||
  fail "no database at data/borrow-checker/db.sqlite in the mounted directory"

echo "ok: $image serves"
