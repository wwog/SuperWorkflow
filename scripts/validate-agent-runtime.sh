#!/usr/bin/env bash
set -euo pipefail

tmp_root="${TMPDIR:-/tmp}"
tmp_root="${tmp_root%/}"
tmp="$(mktemp -d "$tmp_root/sw-agent-runtime.XXXXXX")"

cleanup() {
  case "$tmp" in
    "$tmp_root"/sw-agent-runtime.*) rm -rf -- "$tmp" ;;
  esac
}
trap cleanup EXIT

for required in codex git node; do
  if ! command -v "$required" >/dev/null 2>&1; then
    echo "FAIL: missing dependency: $required" >&2
    exit 1
  fi
done

schema="$tmp/schema"
mkdir -p "$schema"
codex app-server generate-json-schema --experimental --out "$schema" >/dev/null 2>&1

node - "$schema" <<'NODE'
const fs = require("node:fs");
const path = require("node:path");
const dir = process.argv[2];
const read = (name) => JSON.parse(fs.readFileSync(path.join(dir, name), "utf8"));
const methods = (document) =>
  document.oneOf
    .map((entry) => entry?.properties?.method?.const ?? entry?.properties?.method?.enum?.[0])
    .filter(Boolean);

const requests = methods(read("ServerRequest.json"));
const notifications = methods(read("ServerNotification.json"));
const client = methods(read("ClientRequest.json"));

for (const method of [
  "item/commandExecution/requestApproval",
  "item/fileChange/requestApproval",
  "item/permissions/requestApproval",
]) {
  if (!requests.includes(method)) throw new Error(`missing server request: ${method}`);
}
for (const method of [
  "turn/completed",
  "turn/diff/updated",
  "item/agentMessage/delta",
  "item/completed",
  "item/commandExecution/outputDelta",
]) {
  if (!notifications.includes(method)) throw new Error(`missing notification: ${method}`);
}
for (const method of ["thread/start", "thread/resume", "turn/start", "turn/interrupt"]) {
  if (!client.includes(method)) throw new Error(`missing client request: ${method}`);
}

const command = read("CommandExecutionRequestApprovalParams.json");
const file = read("FileChangeRequestApprovalResponse.json");
const commandDecisions = command.definitions.CommandExecutionApprovalDecision.oneOf.flatMap(
  (entry) => entry.enum ?? Object.keys(entry.properties ?? {}),
);
const fileDecisions = file.definitions.FileChangeApprovalDecision.oneOf.flatMap(
  (entry) => entry.enum ?? Object.keys(entry.properties ?? {}),
);
for (const decision of ["accept", "decline", "cancel"]) {
  if (!commandDecisions.includes(decision)) throw new Error(`missing command decision: ${decision}`);
  if (!fileDecisions.includes(decision)) throw new Error(`missing file decision: ${decision}`);
}
console.log("PASS codex protocol exposes bidirectional approvals, streamed responses, diff events, resume and interrupt");
NODE

node - "$tmp/codex-home" <<'NODE'
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const { once } = require("node:events");

(async () => {
  const home = process.argv[2];
  fs.mkdirSync(home, { recursive: true });
  const child = spawn("codex", ["app-server", "--stdio"], {
    stdio: ["pipe", "pipe", "pipe"],
    env: { ...process.env, CODEX_HOME: home },
  });
  let buffer = "";
  let stderr = "";
  child.stderr.on("data", (chunk) => (stderr += chunk));

  const response = new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`initialize timeout: ${stderr}`)), 8000);
    child.stdout.on("data", (chunk) => {
      buffer += chunk;
      const lines = buffer.split("\n");
      buffer = lines.pop() ?? "";
      for (const line of lines) {
        if (!line.trim()) continue;
        const message = JSON.parse(line);
        if (message.id === 1) {
          clearTimeout(timer);
          resolve(message);
          return;
        }
      }
    });
    child.once("error", reject);
    child.once("exit", (code) => reject(new Error(`app-server exited ${code}: ${stderr}`)));
  });

  child.stdin.write(
    JSON.stringify({
      id: 1,
      method: "initialize",
      params: {
        clientInfo: { name: "superworkflow-validation", version: "0.1.0" },
        capabilities: null,
      },
    }) + "\n",
  );

  const message = await response;
  if (message.error || !message.result?.userAgent || !message.result?.codexHome) {
    throw new Error(`unexpected initialize response: ${JSON.stringify(message)}`);
  }
  child.kill("SIGTERM");
  if (child.exitCode === null) await once(child, "exit");
  console.log("PASS codex app-server completes JSON-RPC initialize with a task-local CODEX_HOME");
})().catch((error) => {
  console.error(`FAIL codex handshake: ${error.message}`);
  process.exit(1);
});
NODE

git --version >/dev/null
repo="$tmp/repo"
first="$tmp/worktree-first"
second="$tmp/worktree-second"
mkdir -p "$repo"
git init -q -b main "$repo"
git -C "$repo" config user.name "SuperWorkflow Validation"
git -C "$repo" config user.email "validation@superworkflow.local"
printf 'base\n' >"$repo/shared.txt"
printf 'base\n' >"$repo/feature.txt"
git -C "$repo" add shared.txt feature.txt
git -C "$repo" commit -q -m "base"
base="$(git -C "$repo" rev-parse HEAD)"

git -C "$repo" worktree add -q -b sw/run-first "$first" "$base"
git -C "$repo" worktree add -q -b sw/run-second "$second" "$base"
printf 'first\n' >"$first/feature.txt"
git -C "$first" add feature.txt
git -C "$first" commit -q -m "first change"
printf 'second\n' >"$second/shared.txt"
printf 'second\n' >"$second/feature.txt"
git -C "$second" add shared.txt
git -C "$second" add feature.txt
git -C "$second" commit -q -m "second change"

tree_first="$(git -C "$repo" merge-tree --write-tree main sw/run-first | sed -n '1p')"
merge_first="$(
  git -C "$repo" commit-tree "$tree_first" \
    -p "$base" \
    -p sw/run-first \
    -m "merge sw/run-first"
)"
git -C "$repo" read-tree -m -u "$base" "$merge_first"
git -C "$repo" update-ref refs/heads/main "$merge_first" "$base"

if [[ "$(git -C "$repo" rev-parse main)" != "$merge_first" ]]; then
  echo "FAIL CAS ref update did not land the recorded merge commit" >&2
  exit 1
fi
if [[ "$(git -C "$repo" status --porcelain)" != "" ]] ||
  [[ "$(cat "$repo/shared.txt")" != "base" ]] ||
  [[ "$(cat "$repo/feature.txt")" != "first" ]]; then
  echo "FAIL clean target worktree was not materialized to the merge tree" >&2
  exit 1
fi
echo "PASS non-conflicting change merges through a recorded merge commit and CAS ref update"

if git -C "$repo" update-ref refs/heads/main "$merge_first" "$base" 2>/dev/null; then
  echo "FAIL stale compare-and-swap unexpectedly moved the target branch" >&2
  exit 1
fi
echo "PASS stale merge approval cannot move the target branch after it has advanced"

set +e
git -C "$repo" merge-tree --write-tree main sw/run-second >"$tmp/conflict.txt" 2>&1
conflict_status=$?
set -e
if [[ "$conflict_status" -eq 0 ]]; then
  echo "FAIL expected merge-tree to report a conflict" >&2
  exit 1
fi
if [[ "$(git -C "$repo" status --porcelain)" != "" ]]; then
  echo "FAIL conflict preflight dirtied the target worktree" >&2
  exit 1
fi
echo "PASS conflicting change is detected before touching the target worktree"

set +e
git -C "$second" merge main >"$tmp/second-merge.txt" 2>&1
isolated_status=$?
set -e
if [[ "$isolated_status" -eq 0 ]]; then
  echo "FAIL expected the isolated reconciliation merge to conflict" >&2
  exit 1
fi
printf 'merged\n' >"$second/feature.txt"
git -C "$second" add feature.txt
git -C "$second" commit -q -m "reconcile second change"
git -C "$repo" merge-tree --write-tree main sw/run-second >/dev/null
if [[ "$(cat "$repo/feature.txt")" != "first" ]]; then
  echo "FAIL target content changed during isolated conflict resolution" >&2
  exit 1
fi
echo "PASS conflict resolution and revalidation happen in the isolated worktree"

worktrees="$(git -C "$repo" worktree list --porcelain | grep -c '^worktree ' || true)"
if [[ "$worktrees" -ne 3 ]]; then
  echo "FAIL expected original worktree plus two isolated worktrees" >&2
  exit 1
fi
echo "PASS each run has an independent Git worktree while the original checkout stays untouched until merge"

echo "All agent runtime feasibility checks passed."
