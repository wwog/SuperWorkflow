import assert from "node:assert/strict";
import test from "node:test";
import { uid } from "../web/workflow/uid.js";

test("workflow nodes use native UUIDs when available", (t) => {
  const expected = crypto.randomUUID();
  t.mock.method(crypto, "randomUUID", () => expected);
  assert.equal(uid(), expected);
});

test("workflow nodes get distinct UUIDs over LAN HTTP without randomUUID", (t) => {
  const getRandomValues = crypto.getRandomValues.bind(crypto);
  t.mock.getter(globalThis, "crypto", () => ({ getRandomValues }));
  const ids = Array.from({ length: 80 }, () => uid());
  assert.equal(new Set(ids).size, ids.length);
  for (const id of ids) {
    assert.match(
      id,
      /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
    );
  }
});
