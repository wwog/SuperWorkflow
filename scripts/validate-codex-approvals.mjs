// Drive a real app-server against a deterministic, loopback-only Responses fixture.
// No user credentials, real model, TMM messages or repository access required.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { once } from "node:events";
import { mkdtempSync, mkdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import assert from "node:assert/strict";

const cli = execFileSync("which", ["codex"], { encoding: "utf8" }).trim();
const version = execFileSync(cli, ["--version"], { encoding: "utf8" }).trim();
assert.equal(
  version,
  "codex-cli 0.178.0-alpha.5",
  "Review the protocol before changing the CLI pin",
);
const dir = mkdtempSync(join(tmpdir(), "sw-rpc-"));
const cwd = join(dir, "workspace");
const home = join(dir, "home");
mkdirSync(cwd);
mkdirSync(home);
let requests = 0;
const fixture = createServer((req, res) => {
  req.resume();
  if (!req.url.endsWith("/responses")) {
    res.writeHead(404);
    res.end();
    return;
  }
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  const send = (type, data) =>
    res.write(
      "event: " +
        type +
        "\ndata: " +
        JSON.stringify({ type, ...data }) +
        "\n\n",
    );
  const id = "resp_" + ++requests;
  const item =
    requests === 1
      ? {
          type: "function_call",
          id: "fc_1",
          call_id: "call_1",
          name: "exec_command",
          arguments: JSON.stringify({
            cmd: "printf sw_probe",
            sandbox_permissions: "require_escalated",
            justification: "Run the harmless local printf fixture?",
          }),
        }
      : {
          type: "message",
          id: "msg_1",
          role: "assistant",
          content: [{ type: "output_text", text: "done" }],
        };
  send("response.created", {
    response: { id, status: "in_progress", output: [] },
  });
  send("response.output_item.added", { output_index: 0, item });
  send("response.output_item.done", { output_index: 0, item });
  send("response.completed", {
    response: { id, status: "completed", output: [item] },
  });
  res.end();
});

async function check(action) {
  requests = 0;
  const base = "http://127.0.0.1:" + fixture.address().port + "/v1";
  const child = spawn(
    cli,
    [
      "app-server",
      "--stdio",
      "-c",
      'model_provider="fixture"',
      "-c",
      'model_providers.fixture={name="fixture",base_url="' +
        base +
        '",wire_api="responses"}',
      "-c",
      'model="gpt-5.4"',
      "-c",
      "analytics.enabled=false",
      "-c",
      "check_for_update_on_startup=false",
    ],
    {
      cwd,
      env: { HOME: home, CODEX_HOME: home, PATH: "/usr/bin:/bin", TMPDIR: dir },
      stdio: ["pipe", "pipe", "pipe"],
    },
  );
  const lines = createInterface({ input: child.stdout })[
    Symbol.asyncIterator
  ]();
  let log = "";
  child.stderr.on("data", (chunk) => (log = (log + chunk).slice(-1200)));
  let index = 0,
    commandResult;
  const send = (message) => child.stdin.write(JSON.stringify(message) + "\n");
  const timer = setTimeout(() => child.kill("SIGKILL"), 20000);
  async function wait(match) {
    while (true) {
      const { value, done } = await lines.next();
      assert.ok(!done, "app-server ended early: " + log);
      const m = JSON.parse(value);
      if (m.error) throw Error(JSON.stringify(m.error));
      if (m.method === "error") throw Error(JSON.stringify(m.params));
      if (
        m.method === "item/completed" &&
        m.params.item.type === "commandExecution"
      )
        commandResult = m.params.item;
      if (match(m)) return m;
      if (m.id != null && m.method)
        throw Error("Unexpected approval " + m.method);
    }
  }
  async function rpc(method, params) {
    const id = ++index;
    send({ id, method, params });
    return (await wait((m) => m.id === id && !m.method)).result;
  }
  try {
    await rpc("initialize", {
      clientInfo: { name: "superworkflow_probe", version: "0.1.0" },
      capabilities: { experimentalApi: true },
    });
    send({ method: "initialized" });
    const opts = {
      cwd,
      approvalPolicy: "on-request",
      sandbox: "workspace-write",
      modelProvider: "fixture",
      model: "gpt-5.4",
    };
    const { thread } = await rpc("thread/start", opts);
    const { turn } = await rpc("turn/start", {
      threadId: thread.id,
      input: [{ type: "text", text: "Local fixture", text_elements: [] }],
    });
    const request = await wait(
      (m) =>
        m.method === "item/commandExecution/requestApproval" ||
        m.method === "turn/completed",
    );
    assert.equal(
      request.method,
      "item/commandExecution/requestApproval",
      JSON.stringify(request.params),
    );
    assert.equal(request.params.threadId, thread.id);
    assert.equal(request.params.turnId, turn.id);
    assert.match(
      request.params.command,
      /^(?:\/bin\/(?:ba|z)?sh -l?c ')?printf sw_probe'?$/,
    );
    await new Promise((resolve) => setTimeout(resolve, 300));
    assert.equal(requests, 1);
    send({ id: request.id, result: { decision: action } });
    const result = (await wait((m) => m.method === "turn/completed")).params
      .turn;
    assert.equal(result.id, turn.id);
    if (action === "accept")
      assert.equal(commandResult?.aggregatedOutput?.trim(), "sw_probe");
    else assert.ok(!commandResult?.aggregatedOutput?.includes("sw_probe"));
    assert.equal(
      result.status,
      action === "cancel" ? "interrupted" : "completed",
    );
    const resumed = await rpc("thread/resume", {
      ...opts,
      threadId: thread.id,
    });
    assert.equal(resumed.thread.id, thread.id);
    console.log("PASS", action, result.status, "thread/resume");
  } finally {
    clearTimeout(timer);
    if (child.exitCode === null && child.signalCode === null) {
      child.kill();
      await once(child, "exit");
    }
  }
}

try {
  fixture.listen(0, "127.0.0.1");
  await once(fixture, "listening");
  for (const decision of ["accept", "decline", "cancel"]) await check(decision);
} finally {
  fixture.close();
  rmSync(dir, { recursive: true, force: true });
}
