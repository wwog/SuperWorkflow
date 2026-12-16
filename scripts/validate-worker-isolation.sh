#!/usr/bin/env bash
# macOS probe using synthetic host data. No real repository or credentials.
set -euo pipefail
root="$(mktemp -d)"
root="$(cd "$root" && pwd -P)"
trap 'rm -rf -- "$root"' EXIT
mkdir -p "$root"/{projection,host/.git/refs/heads}
cd "$root"
for f in host/auth.json host/.git/refs/heads/main host/runtime.db; do
  echo private > "$f"
done
echo source > projection/source
ln -s "$root/host/auth.json" projection/link
cd projection
env -i PATH=/usr/bin:/bin HOME="$root/projection" sandbox-exec -D PROJECT="$root/projection" -p '
(version 1)
(deny default)
(import "dyld-support.sb")
(allow process-exec process-fork sysctl-read)
(allow file-map-executable file-read* (subpath "/private/var/db/dyld") (subpath "/usr/lib") (subpath "/System") (subpath "/bin") (literal "/dev/null"))
(allow file-read-metadata (path-ancestors (param "PROJECT")))
(allow file-read* file-write* (subpath (param "PROJECT")))
' /bin/bash -ec '
  read text < source
  test "$text" = source
  echo changed > result
  for f in ../host/auth.json ../host/.git/refs/heads/main ../host/runtime.db link; do
    if (read value < "$f") || (echo overwrite > "$f"); then exit 1; fi
  done
'
test "$(cat result)" = changed
echo "PASS isolated shell can edit the projection but cannot access synthetic host files"
