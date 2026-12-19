// SPDX-License-Identifier: GPL-3.0-or-later
// Measure Sculta's own, unmodified wasm32 release via its public C ABI.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const count = Number(process.env.FORMO_AUDIT_RUNS ?? 9);
assert(Number.isInteger(count) && count > 0);
const binary = readFileSync(process.argv[2]);
const { instance: { exports: api } } = await WebAssembly.instantiate(binary, {});
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });
const memory = () => ({
  rss: process.memoryUsage.rss(),
  peak_rss: process.resourceUsage().maxRSS * 1024,
  wasm: api.memory.buffer.byteLength,
});

function result(len) {
  assert.equal(len, api.sculta_result_len());
  const text = decoder.decode(new Uint8Array(api.memory.buffer, api.sculta_result_ptr(), len));
  return api.sculta_result_is_err() ? { ok: false, message: text } : JSON.parse(text);
}

function run(session, code) {
  const bytes = encoder.encode(code);
  const address = api.sculta_alloc(bytes.length);
  try {
    new Uint8Array(api.memory.buffer, address, bytes.length).set(bytes);
    return result(api.sculta_session_eval(session, address, bytes.length, 0, 1));
  } finally {
    api.sculta_dealloc(address, bytes.length);
  }
}

for (const [n, invalid] of [[1, false], [32, false], [128, false], [128, true]]) {
  const code = Array.from({ length: n }, (_, i) => "wall" + i + " = box(4, 0.2, 3)\n")
    .join("") + (invalid ? "bad = box(-1, 1, 1)\n" : "");
  const samples = [];
  const before = memory();
  let values;
  for (let i = 0; i <= count; ++i) {
    const id = api.sculta_session_new();
    try {
      const t = process.hrtime.bigint();
      const reply = run(id, code);
      const ns = Number(process.hrtime.bigint() - t);
      const doc = result(api.sculta_session_inspect(id));
      assert.equal(reply.ok, !invalid);
      assert.equal(doc.ok, true);
      const parts = Object.values(doc.parts);
      assert.equal(parts.length, invalid ? 0 : n);
      assert(parts.every(p => p.watertight && p.faces === 6 && Math.abs(p.volume - 2.4) < 1e-12));
      if (!invalid) assert.deepEqual(reply.parts, doc.parts);
      const item = { ok: reply.ok, parts: parts.length, error: reply.message };
      if (!i) values = item;
      else {
        assert.deepEqual(item, values);
        samples.push({ ns, stable: true });
      }
    } finally {
      api.sculta_session_free(id);
    }
  }
  console.log(JSON.stringify({ case: invalid ? "wasm.reject" : "wasm.eval." + n,
    calls: 1, values, samples, before, after: memory() }));
}
