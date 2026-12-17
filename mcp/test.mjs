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

// Live rooms: two people and a stale writer.
const room = "r" + "abc123".repeat(3);
const sync = (body) => post(`/live/${room}/sync`, body);
const first = (await sync({ rev: -1, name: "Ann", since: -1 })).body;
assert.equal(first.rev, 0);
assert.equal(first.scene, "", "a new room is empty");
const pushed = (await sync({ rev: 0, name: "Ann", since: -1, scene: JSON.stringify({ objects: [{ name: "A" }] }), say: "hello" })).body;
assert.equal(pushed.accepted, true);
assert.equal(pushed.rev, 1);
const join = (await sync({ rev: -1, name: "Bob", since: -1 })).body;
assert.equal(JSON.parse(join.scene).objects[0].name, "A", "joiners receive the scene");
assert.equal(join.chat[0].text, "hello");
assert.deepEqual(join.members, ["Ann", "Bob"]);
const bob = (await sync({ rev: 1, name: "Bob", since: join.chat.at(-1).id, scene: JSON.stringify({ objects: [{ name: "A" }, { name: "B" }] }) })).body;
assert.equal(bob.accepted, true);
const stale = (await sync({ rev: 1, name: "Ann", since: 0, scene: JSON.stringify({ objects: [] }) })).body;
assert.equal(stale.accepted, false, "a stale writer is refused");
assert.equal(JSON.parse(stale.scene).objects.length, 2, "and receives the newest scene");
assert.equal((await sync({ rev: 2, name: "Ann", since: 99 })).body.scene, undefined, "nothing new, nothing sent");
assert.equal((await fetch(`${base}/live/short/sync`, { method: "POST", body: "{}" })).status, 404);
assert.equal((await post(`/live/${room}/sync`, { rev: 2, name: "Ann", scene: "not json" })).body.accepted, false);

// Accounts.
const who = "tester" + Math.floor(Math.random() * 1e6);
assert.equal((await post("/auth/register", { name: "x", password: "longenough" })).status, 400, "short names are refused");
assert.equal((await post("/auth/register", { name: who, password: "short" })).status, 400, "short passwords are refused");
const made = await post("/auth/register", { name: who, password: "correct horse" });
assert.equal(made.status, 200);
assert.match(made.body.token, /^[0-9a-f]{64}$/);
assert.equal((await post("/auth/register", { name: who.toUpperCase(), password: "another one 1" })).status, 409, "names are unique, ignoring case");
const again = await post("/auth/login", { name: who.toLowerCase(), password: "correct horse" });
assert.equal(again.status, 200);
assert.equal(again.body.name, who, "the name keeps its capitals");
assert.equal((await post("/auth/login", { name: who, password: "wrong password" })).status, 401);
assert.equal((await post("/auth/login", { name: "nobodyhere", password: "wrong password" })).status, 401);
assert.equal((await post("/auth/me", { token: again.body.token })).body.name, who);
assert.equal((await post("/auth/me", { token: "0".repeat(64) })).status, 401);
assert.equal((await post("/auth/login", { name: who, password: "wrong password", soft: true })).status, 200, "soft errors answer 200");
assert.equal((await post("/auth/login", { name: who, password: "wrong password", soft: true })).body.error, "Wrong username or password.");
await post("/auth/logout", { token: again.body.token });
assert.equal((await post("/auth/me", { token: again.body.token })).status, 401, "logging out ends the session");
assert.equal((await post("/auth/me", { token: made.body.token })).status, 200, "other sessions stay");
for (let i = 0; i < 9; i++) await post("/auth/login", { name: who, password: "bad guess " + i });
assert.equal((await post("/auth/login", { name: who, password: "correct horse" })).status, 429, "too many wrong tries are locked out");
const state = "a1b2c3d4".repeat(4);
assert.deepEqual((await post("/auth/discord/poll", { state })).body, { pending: true });
const start = await fetch(`${base}/auth/discord/start?state=${state}`, { redirect: "manual" });
assert.ok([302, 503].includes(start.status), "Discord start redirects, or says it isn't set up");
if (start.status === 302) assert.match(start.headers.get("location"), /discord\.com\/oauth2\/authorize\?client_id=1582670785263444042/);
assert.equal((await fetch(`${base}/auth/discord/callback?state=${state}`)).status, 400);
console.log("all checks passed");
