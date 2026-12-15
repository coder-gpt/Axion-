// Plays both the AI client and the app against a running server.
import assert from "node:assert/strict";
const base = process.argv[2];
const key = "t".repeat(40);
const post = async (path, body) => {
  const r = await fetch(base + path, { method: "POST", body: JSON.stringify(body), headers: { "content-type": "application/json" } });
  const t = await r.text();
  return { status: r.status, body: t ? JSON.parse(t) : null };
};
const rpc = (method, params, id = 1) => post(`/mcp/${key}`, { jsonrpc: "2.0", id, method, params });
const call = async (name, args) => (await rpc("tools/call", { name, arguments: args })).body.result;

const init = await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {} });
assert.equal(init.body.result.protocolVersion, "2025-06-18");
assert.equal((await post(`/mcp/${key}`, { jsonrpc: "2.0", method: "notifications/initialized" })).status, 202);
assert.equal((await rpc("tools/list")).body.result.tools.length, 4);
assert.equal((await fetch(`${base}/mcp/${key}`)).status, 405);
assert.equal((await fetch(`${base}/mcp/short`, { method: "POST" })).status, 404);
assert.match((await call("get_scene", {})).content[0].text, /isn't connected/);

// A pretend app that polls and confirms whatever arrives.
let running = true, results = [];
const seen = [];
const app = (async () => {
  while (running) {
    const r = await post(`/app/${key}/poll`, { scene: [{ name: "Block 1" }], results });
    results = r.body.commands.map((c) => ({ id: c.id, ok: true, message: `applied ${c.tool}` }));
    seen.push(...r.body.commands);
    await new Promise((d) => setTimeout(d, 500));
  }
})();
await new Promise((d) => setTimeout(d, 800));
assert.match((await call("get_scene", {})).content[0].text, /Block 1/);
const added = await call("add_objects", { objects: [{ shape: "Wedge", position: [0, 1, 0], size: [2, 2, 2] }] });
assert.equal(added.content[0].text, "applied add_objects");
assert.equal(added.isError, false);
assert.equal((await call("add_objects", { objects: [{ shape: "Cone", position: [0, 0, 0], size: [1, 1, 1] }] })).isError, true);
assert.equal(seen.length, 1, "bad input must never reach the app");
running = false; await app;
console.log("all checks passed");
