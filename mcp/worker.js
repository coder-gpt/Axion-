// Axion MCP server: a relay between an AI client and the app.
//
//   POST /mcp/<key>        MCP (Streamable HTTP, JSON replies), used by the AI client
//   POST /app/<key>/poll   used by the app: sends its scene and results, receives commands
//
// <key> is a long random string made by the app. It is the only password, and only its
// SHA-256 is stored. Needs a D1 binding called DB with the tables in schema.sql.

const ONLINE_MS = 15000;   // the app counts as connected this long after its last poll
const WAIT_MS = 700;       // how often a tool call looks for the app's answer
const WAITS = 28;          // about 20 s, and well inside the free plan's query limit
const MAX_BODY = 256 * 1024;
const LIVE_MAX = 900 * 1024;   // a shared scene, as text
const LIVE_ONLINE_MS = 15000;  // a collaborator counts as present this long after their last sync
const PROTOCOLS = ["2025-11-25", "2025-06-18", "2025-03-26"];

const MATERIALS = ["Plastic", "SmoothPlastic", "Neon", "Wood", "Concrete", "Brick", "Metal", "Grass", "Ice", "Glass"];
const COMPONENTS = ["PointLight", "SpotLight", "Sound", "Fire", "Smoke", "Sparkles", "Particles", "Magic", "Rain", "Snow", "Water", "Script"];

const vec = (description) => ({
  type: "array", items: { type: "number" }, minItems: 3, maxItems: 3, description,
});
const objectProps = {
  position: vec("[x, y, z] of the centre, in studs. Y is up; the floor is y = 0."),
  size: vec("[x, y, z] in studs"),
  rotation: vec("[x, y, z] in degrees"),
  color: { type: "string", pattern: "^#[0-9a-fA-F]{6}$", description: "#rrggbb" },
  anchored: { type: "boolean", description: "true (default) = stays put. false = falls when simulated and in Roblox." },
  collide: { type: "boolean", description: "Whether it is solid (default true)." },
  material: { type: "string", enum: MATERIALS, description: "Roblox material" },
  transparency: { type: "number", minimum: 0, maximum: 1, description: "0 solid, 1 invisible" },
  bounce: { type: "number", minimum: 0, maximum: 1 },
  friction: { type: "number", minimum: 0, maximum: 1 },
  components: {
    type: "array", maxItems: 12,
    description: "Replaces the object's components. Each becomes a child of the Roblox part.",
    items: {
      type: "object",
      required: ["type"],
      properties: {
        type: { type: "string", enum: COMPONENTS },
        color: { type: "string", pattern: "^#[0-9a-fA-F]{6}$", description: "Lights only" },
        brightness: { type: "number", minimum: 0, maximum: 20, description: "Lights only" },
        range: { type: "number", minimum: 0, maximum: 60, description: "Lights only" },
        sound_id: { type: "string", maxLength: 100, description: "Sound only: Roblox asset id" },
        volume: { type: "number", minimum: 0, maximum: 10, description: "Sound only" },
        loop: { type: "boolean", description: "Sound only" },
        name: { type: "string", maxLength: 40, description: "Script only" },
        source: { type: "string", maxLength: 20000, description: "Script only: Lua source" },
      },
    },
  },
};

const TOOLS = [
  {
    name: "get_scene",
    description: "List the objects in the project that is open in Axion.",
    inputSchema: { type: "object", properties: {} },
    annotations: { readOnlyHint: true },
  },
  {
    name: "add_objects",
    description:
      "Add shapes to the open project. Units are studs, Y is up. An object rests on the floor " +
      "when position y is half its height. Cylinders stand along Y. A Wedge has its tall face " +
      "at +Z and slopes down towards -Z. Add everything for one model in as few calls as possible.",
    inputSchema: {
      type: "object",
      required: ["objects"],
      properties: {
        objects: {
          type: "array", minItems: 1, maxItems: 100,
          items: {
            type: "object",
            required: ["shape", "position", "size"],
            properties: {
              shape: { type: "string", enum: ["Block", "Ball", "Cylinder", "Wedge"] },
              name: { type: "string", maxLength: 40 },
              ...objectProps,
            },
          },
        },
      },
    },
  },
  {
    name: "update_object",
    description: "Change one object: move, resize, rotate, recolour, rename, physics (anchored, collide, material, transparency, bounce, friction) or components. Only given fields change.",
    inputSchema: {
      type: "object",
      required: ["name"],
      properties: {
        name: { type: "string", description: "Current name, as shown by get_scene" },
        new_name: { type: "string", maxLength: 40 },
        ...objectProps,
      },
    },
  },
  {
    name: "delete_objects",
    description: "Delete objects by name. The user can undo this in the app.",
    inputSchema: {
      type: "object",
      required: ["names"],
      properties: { names: { type: "array", items: { type: "string" }, minItems: 1, maxItems: 100 } },
    },
    annotations: { destructiveHint: true },
  },
];

// ---- input checks: the app only ever receives well-formed commands ----

const isVec = (v) =>
  Array.isArray(v) && v.length === 3 && v.every((n) => Number.isFinite(n) && Math.abs(n) <= 2048);
const isName = (s) => typeof s === "string" && s.length > 0 && s.length <= 40;

function checkFields(o) {
  for (const key of ["position", "size", "rotation"]) {
    if (o[key] !== undefined && !isVec(o[key])) return `${key} must be three numbers within 2048`;
  }
  if (o.size !== undefined && o.size.some((n) => n < 0.05)) return "size must be at least 0.05";
  if (o.color !== undefined && !/^#[0-9a-fA-F]{6}$/.test(o.color)) return "color must be #rrggbb";
  for (const key of ["anchored", "collide"]) {
    if (o[key] !== undefined && typeof o[key] !== "boolean") return `${key} must be true or false`;
  }
  if (o.material !== undefined && !MATERIALS.includes(o.material)) return `material must be one of ${MATERIALS.join(", ")}`;
  for (const key of ["transparency", "bounce", "friction"]) {
    if (o[key] !== undefined && !(Number.isFinite(o[key]) && o[key] >= 0 && o[key] <= 1)) return `${key} must be 0 to 1`;
  }
  if (o.components !== undefined) {
    if (!Array.isArray(o.components) || o.components.length > 12) return "components must be a list of at most 12";
    for (const c of o.components) {
      if (!c || !COMPONENTS.includes(c.type)) return `component type must be one of ${COMPONENTS.join(", ")}`;
      if (c.color !== undefined && !/^#[0-9a-fA-F]{6}$/.test(c.color)) return "component color must be #rrggbb";
      for (const key of ["brightness", "range", "volume"]) {
        if (c[key] !== undefined && !(Number.isFinite(c[key]) && c[key] >= 0 && c[key] <= 60)) return `${key} is out of range`;
      }
      if (c.source !== undefined && (typeof c.source !== "string" || c.source.length > 20000)) return "script source is too long";
    }
  }
  return null;
}

function check(tool, args) {
  if (tool === "add_objects") {
    const list = args.objects;
    if (!Array.isArray(list) || list.length < 1 || list.length > 100) return "objects needs 1 to 100 items";
    for (const o of list) {
      if (!o || !["Block", "Ball", "Cylinder", "Wedge"].includes(o.shape)) return "unknown shape";
      if (!o.position || !o.size) return "every object needs position and size";
      if (o.name !== undefined && !isName(o.name)) return "names are 1 to 40 characters";
      const bad = checkFields(o);
      if (bad) return bad;
    }
  } else if (tool === "update_object") {
    if (!isName(args.name)) return "name is required";
    if (args.new_name !== undefined && !isName(args.new_name)) return "names are 1 to 40 characters";
    return checkFields(args);
  } else if (tool === "delete_objects") {
    if (!Array.isArray(args.names) || !args.names.length || args.names.length > 100 || !args.names.every(isName)) {
      return "names needs 1 to 100 object names";
    }
  }
  return null;
}

// ---- helpers ----

const json = (body, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
const reply = (id, result) => json({ jsonrpc: "2.0", id, result });
const fail = (id, code, message, status = 200) =>
  json({ jsonrpc: "2.0", id, error: { code, message } }, status);
const text = (message, isError = false) => ({ content: [{ type: "text", text: message }], isError });
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

async function sha256(value) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

async function readJson(request, limit = MAX_BODY) {
  const body = await request.text();
  if (body.length > limit) throw new Error("too large");
  return JSON.parse(body);
}

// ---- the app side ----

async function poll(env, session, body) {
  const now = Date.now();
  const row = await env.DB.prepare("SELECT seen, scene FROM sessions WHERE id = ?").bind(session).first();
  const scene = body.scene === undefined ? null : JSON.stringify(body.scene);

  // Write only when something changed, to stay inside the free daily write limit.
  if (!row) {
    await env.DB.prepare("INSERT OR REPLACE INTO sessions (id, seen, scene) VALUES (?, ?, ?)")
      .bind(session, now, scene ?? "[]").run();
  } else if (now - row.seen > 5000 || (scene !== null && scene !== row.scene)) {
    await env.DB.prepare("UPDATE sessions SET seen = ?, scene = ? WHERE id = ?")
      .bind(now, scene ?? row.scene, session).run();
  }

  for (const r of (Array.isArray(body.results) ? body.results : []).slice(0, 20)) {
    await env.DB.prepare("UPDATE commands SET state = 'done', result = ? WHERE id = ? AND session = ?")
      .bind(JSON.stringify({ ok: !!r.ok, message: String(r.message ?? "").slice(0, 2000) }), r.id, session)
      .run();
  }

  const waiting = await env.DB.prepare(
    "SELECT id, body FROM commands WHERE session = ? AND state = 'new' ORDER BY id LIMIT 10",
  ).bind(session).all();
  const commands = waiting.results.map((c) => ({ id: c.id, ...JSON.parse(c.body) }));
  if (commands.length) {
    // Marked as sent so a command is never applied twice.
    await env.DB.prepare(
      `UPDATE commands SET state = 'sent' WHERE id IN (${commands.map(() => "?").join(",")})`,
    ).bind(...commands.map((c) => c.id)).run();
  }
  return json({ commands });
}

// ---- live rooms: several people editing one scene, with chat ----

const cleanName = (s) => String(s ?? "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 24) || "Player";

// The room code is the only secret. A sync does three things: pushes the sender's scene (accepted only
// if it was based on the newest revision), posts a chat line, and returns what is new.
async function live(env, room, body) {
  const now = Date.now();
  let row = await env.DB.prepare("SELECT rev, scene FROM live_rooms WHERE id = ?").bind(room).first();
  if (!row) {
    // Tidy up rooms nobody has used for a week.
    const old = (await env.DB.prepare("SELECT id FROM live_rooms WHERE updated < ? LIMIT 20").bind(now - 7 * 86400000).all()).results;
    for (const { id } of old) {
      await env.DB.batch([
        env.DB.prepare("DELETE FROM live_chat WHERE room = ?").bind(id),
        env.DB.prepare("DELETE FROM live_members WHERE room = ?").bind(id),
        env.DB.prepare("DELETE FROM live_rooms WHERE id = ?").bind(id),
      ]);
    }
    await env.DB.prepare("INSERT OR IGNORE INTO live_rooms (id, rev, scene, updated) VALUES (?, 0, '', ?)").bind(room, now).run();
    row = (await env.DB.prepare("SELECT rev, scene FROM live_rooms WHERE id = ?").bind(room).first()) ?? { rev: 0, scene: "" };
  }

  const name = cleanName(body.name);
  const clientRev = Number.isInteger(body.rev) ? body.rev : -1;
  let rev = row.rev;
  let accepted = false;
  if (typeof body.scene === "string" && clientRev === row.rev) {
    let ok = body.scene.length > 0 && body.scene.length <= LIVE_MAX;
    if (ok) {
      try {
        ok = typeof JSON.parse(body.scene) === "object";
      } catch {
        ok = false;
      }
    }
    if (ok) {
      // Only the newest revision wins; a stale writer is told to merge first.
      const done = await env.DB.prepare("UPDATE live_rooms SET rev = rev + 1, scene = ?, updated = ? WHERE id = ? AND rev = ?")
        .bind(body.scene, now, room, row.rev).run();
      if (done.meta.changes) {
        rev = row.rev + 1;
        accepted = true;
      } else {
        row = await env.DB.prepare("SELECT rev, scene FROM live_rooms WHERE id = ?").bind(room).first();
        rev = row.rev;
      }
    }
  }

  if (typeof body.say === "string" && body.say.trim()) {
    await env.DB.prepare("INSERT INTO live_chat (room, who, text, at) VALUES (?, ?, ?, ?)")
      .bind(room, name, body.say.trim().slice(0, 500), now).run();
    await env.DB.prepare(
      "DELETE FROM live_chat WHERE room = ? AND id <= COALESCE((SELECT id FROM live_chat WHERE room = ? ORDER BY id DESC LIMIT 1 OFFSET 200), 0)",
    ).bind(room, room).run();
  }

  // Presence: written at most every 5 seconds per person, to stay inside the free write limit.
  const me = await env.DB.prepare("SELECT seen FROM live_members WHERE room = ? AND name = ?").bind(room, name).first();
  if (!me || now - me.seen > 5000) {
    await env.DB.prepare("INSERT OR REPLACE INTO live_members (room, name, seen) VALUES (?, ?, ?)").bind(room, name, now).run();
  }
  const members = (await env.DB.prepare("SELECT name FROM live_members WHERE room = ? AND seen > ? ORDER BY name LIMIT 30")
    .bind(room, now - LIVE_ONLINE_MS).all()).results.map((m) => m.name);

  const since = Number.isInteger(body.since) ? body.since : -1;
  let chat = since < 0
    ? (await env.DB.prepare("SELECT id, who, text, at FROM live_chat WHERE room = ? ORDER BY id DESC LIMIT 30").bind(room).all()).results.reverse()
    : (await env.DB.prepare("SELECT id, who, text, at FROM live_chat WHERE room = ? AND id > ? ORDER BY id LIMIT 50").bind(room, since).all()).results;

  const stale = !accepted && clientRev !== rev;
  return json({ rev, accepted, scene: stale ? row.scene : undefined, chat, members });
}

// ---- the AI side ----

async function callTool(env, session, tool, args) {
  const row = await env.DB.prepare("SELECT seen, scene FROM sessions WHERE id = ?").bind(session).first();
  if (!row || Date.now() - row.seen > ONLINE_MS) {
    return text("Axion isn't connected. Ask the user to open a project and turn on AI control.", true);
  }
  if (tool === "get_scene") return text(row.scene);

  const problem = check(tool, args);
  if (problem) return text(problem, true);

  await env.DB.prepare("DELETE FROM commands WHERE created < ?").bind(Date.now() - 600000).run();
  const made = await env.DB.prepare(
    "INSERT INTO commands (session, body, state, created) VALUES (?, ?, 'new', ?) RETURNING id",
  ).bind(session, JSON.stringify({ tool, args }), Date.now()).first();

  for (let i = 0; i < WAITS; i++) {
    await sleep(WAIT_MS);
    const done = await env.DB.prepare("SELECT result FROM commands WHERE id = ? AND state = 'done'")
      .bind(made.id).first();
    if (done) {
      const result = JSON.parse(done.result);
      return text(result.message || (result.ok ? "Done." : "Failed."), !result.ok);
    }
  }
  // Withdraw it, so it can't happen later behind the AI's back.
  const gone = await env.DB.prepare("DELETE FROM commands WHERE id = ? AND state = 'new'").bind(made.id).run();
  return text(
    gone.meta.changes
      ? "The app didn't pick this up, so nothing changed. Is it still open?"
      : "The app received this but didn't confirm. Check with get_scene before trying again.",
    true,
  );
}

async function mcp(env, session, message) {
  if (!message || message.jsonrpc !== "2.0" || typeof message.method !== "string") {
    return fail(null, -32600, "Invalid request", 400);
  }
  const { id, method, params = {} } = message;
  if (id === undefined) return new Response(null, { status: 202 }); // a notification

  switch (method) {
    case "initialize":
      return reply(id, {
        protocolVersion: PROTOCOLS.includes(params.protocolVersion) ? params.protocolVersion : PROTOCOLS[0],
        capabilities: { tools: {} },
        serverInfo: { name: "blend-rust", version: "0.1.0" },
      });
    case "ping":
      return reply(id, {});
    case "tools/list":
      return reply(id, { tools: TOOLS });
    case "tools/call": {
      if (!TOOLS.some((t) => t.name === params.name)) return fail(id, -32602, "Unknown tool");
      return reply(id, await callTool(env, session, params.name, params.arguments ?? {}));
    }
    default:
      return fail(id, -32601, "Method not found");
  }
}

// ---- accounts ----
// Passwords are stored as salted PBKDF2 hashes, and sessions as hashes of a random token,
// so a copy of the database holds nothing that signs anyone in.

const DISCORD_CLIENT_ID = "1582670785263444042";
const SESSION_DAYS = 90;
const hex = (bytes) => [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("");
const fromHex = (h) => new Uint8Array(h.match(/../g).map((b) => parseInt(b, 16)));

async function hashPassword(password, salt) {
  const key = await crypto.subtle.importKey("raw", new TextEncoder().encode(password), "PBKDF2", false, ["deriveBits"]);
  return hex(await crypto.subtle.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt, iterations: 100000 }, key, 256));
}

function same(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

// At most `max` tries per key in each window; returns false when the key is used up.
async function allow(env, key, max, windowMs, count = true) {
  const now = Date.now();
  const row = await env.DB.prepare("SELECT n, since FROM auth_tries WHERE key = ?").bind(key).first();
  if (!row || now - row.since > windowMs) {
    if (count) await env.DB.prepare("INSERT OR REPLACE INTO auth_tries (key, n, since) VALUES (?, 1, ?)").bind(key, now).run();
    return true;
  }
  if (row.n >= max) return false;
  if (count) await env.DB.prepare("UPDATE auth_tries SET n = n + 1 WHERE key = ?").bind(key).run();
  return true;
}

async function startSession(env, user) {
  const token = hex(crypto.getRandomValues(new Uint8Array(32)));
  const now = Date.now();
  await env.DB.batch([
    env.DB.prepare("DELETE FROM auth_sessions WHERE created < ?").bind(now - SESSION_DAYS * 86400000),
    env.DB.prepare("INSERT INTO auth_sessions (token, user, created) VALUES (?, ?, ?)").bind(await sha256(token), user, now),
  ]);
  return token;
}

async function userOf(env, token) {
  if (typeof token !== "string" || !/^[0-9a-f]{64}$/.test(token)) return null;
  return env.DB.prepare(
    "SELECT users.id AS id, users.display AS name, users.discord_id AS discord FROM auth_sessions JOIN users ON users.id = auth_sessions.user WHERE auth_sessions.token = ? AND auth_sessions.created > ?",
  ).bind(await sha256(token), Date.now() - SESSION_DAYS * 86400000).first();
}

const NAME = /^[A-Za-z0-9_]{3,20}$/;

async function account(env, request, action, body) {
  const ip = request.headers.get("cf-connecting-ip") ?? "local";
  if (action === "register" || action === "login") {
    const name = typeof body.name === "string" ? body.name.trim() : "";
    const password = typeof body.password === "string" ? body.password : "";
    if (!NAME.test(name)) return json({ error: "Usernames are 3 to 20 letters, numbers or underscores." }, 400);
    if (password.length < 8 || password.length > 128) return json({ error: "Passwords are 8 to 128 characters." }, 400);
    const lower = name.toLowerCase();
    if (action === "register") {
      if (!(await allow(env, "reg:" + ip, 10, 3600000))) return json({ error: "Too many new accounts from here. Try again later." }, 429);
      const salt = crypto.getRandomValues(new Uint8Array(16));
      const made = await env.DB.prepare("INSERT OR IGNORE INTO users (name, display, salt, hash, created) VALUES (?, ?, ?, ?, ?)")
        .bind(lower, name, hex(salt), await hashPassword(password, salt), Date.now()).run();
      if (!made.meta.changes) return json({ error: "That username is taken." }, 409);
      const user = await env.DB.prepare("SELECT id FROM users WHERE name = ?").bind(lower).first();
      return json({ token: await startSession(env, user.id), name });
    }
    if (!(await allow(env, "user:" + lower, 8, 600000, false)) || !(await allow(env, "ip:" + ip, 30, 600000, false))) {
      return json({ error: "Too many wrong tries. Wait ten minutes." }, 429);
    }
    const row = await env.DB.prepare("SELECT id, display, salt, hash FROM users WHERE name = ?").bind(lower).first();
    // Hash even when there is no such user, so the time taken doesn't give the name away.
    const salt = row?.salt ? fromHex(row.salt) : new Uint8Array(16);
    const hash = await hashPassword(password, salt);
    if (!row || !row.hash || !same(hash, row.hash)) {
      await allow(env, "user:" + lower, 8, 600000);
      await allow(env, "ip:" + ip, 30, 600000);
      return json({ error: "Wrong username or password." }, 401);
    }
    return json({ token: await startSession(env, row.id), name: row.display });
  }
  if (action === "me") {
    const user = await userOf(env, body.token);
    return user ? json({ name: user.name, discord: Boolean(user.discord) }) : json({ error: "Signed out." }, 401);
  }
  if (action === "logout") {
    if (typeof body.token === "string" && /^[0-9a-f]{64}$/.test(body.token)) {
      await env.DB.prepare("DELETE FROM auth_sessions WHERE token = ?").bind(await sha256(body.token)).run();
    }
    return json({ ok: true });
  }
  return json({ error: "Not found" }, 404);
}

const page = (message, status = 200) =>
  new Response(
    `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Axion</title><body style="font:18px system-ui;background:#0a0c12;color:#f3f5fb;display:grid;place-items:center;min-height:100vh;margin:0;text-align:center"><p style="max-width:20em;padding:24px">${message}</p>`,
    { status, headers: { "content-type": "text/html; charset=utf-8" } },
  );

// Sign in with Discord. The app opens /auth/discord/start in a browser and polls with the
// same random `state`; Discord sends the browser back to /auth/discord/callback.
async function discord(env, request, url, step) {
  const state = url.searchParams.get("state") ?? "";
  const valid = /^[a-z0-9]{24,64}$/.test(state);
  const redirect = `${url.origin}/auth/discord/callback`;
  if (step === "start") {
    if (!env.DISCORD_CLIENT_SECRET) return page("Sign in with Discord isn't set up on this server yet.", 503);
    if (!valid) return page("That sign-in link is not valid.", 400);
    const go = new URL("https://discord.com/oauth2/authorize");
    go.search = new URLSearchParams({ client_id: DISCORD_CLIENT_ID, response_type: "code", scope: "identify", redirect_uri: redirect, state, prompt: "none" });
    return Response.redirect(go.toString(), 302);
  }
  if (step === "callback") {
    const code = url.searchParams.get("code");
    if (!env.DISCORD_CLIENT_SECRET || !valid || !code) return page("Discord sign-in was cancelled or is not valid. You can close this tab.", 400);
    const tokens = await fetch("https://discord.com/api/oauth2/token", {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ client_id: DISCORD_CLIENT_ID, client_secret: env.DISCORD_CLIENT_SECRET, grant_type: "authorization_code", code, redirect_uri: redirect }),
    });
    if (!tokens.ok) return page("Discord did not accept the sign-in. Go back to Axion and try again.", 400);
    const me = await fetch("https://discord.com/api/users/@me", { headers: { authorization: "Bearer " + (await tokens.json()).access_token } });
    if (!me.ok) return page("Could not read your Discord name. Try again.", 400);
    const profile = await me.json();
    const id = String(profile.id ?? "");
    if (!/^[0-9]{5,25}$/.test(id)) return page("Discord sent something unexpected.", 400);
    let user = await env.DB.prepare("SELECT id, display FROM users WHERE discord_id = ?").bind(id).first();
    if (!user) {
      // A free Axion username, made from the Discord one.
      const base = (String(profile.global_name ?? profile.username ?? "player").replace(/[^A-Za-z0-9_]/g, "").slice(0, 14) || "player");
      for (let n = 0; !user && n < 20; n++) {
        const name = n ? `${base}${Math.floor(Math.random() * 9000 + 1000)}` : base;
        const padded = name.length < 3 ? name + "_ax" : name;
        const made = await env.DB.prepare("INSERT OR IGNORE INTO users (name, display, salt, hash, discord_id, created) VALUES (?, ?, '', '', ?, ?)")
          .bind(padded.toLowerCase(), padded, id, Date.now()).run();
        if (made.meta.changes) user = await env.DB.prepare("SELECT id, display FROM users WHERE discord_id = ?").bind(id).first();
      }
      if (!user) return page("Could not make an account. Try again.", 500);
    }
    const token = await startSession(env, user.id);
    await env.DB.batch([
      env.DB.prepare("DELETE FROM discord_logins WHERE created < ?").bind(Date.now() - 600000),
      env.DB.prepare("INSERT OR REPLACE INTO discord_logins (state, token, name, created) VALUES (?, ?, ?, ?)").bind(state, token, user.display, Date.now()),
    ]);
    return page("Signed in as " + user.display.replace(/[^A-Za-z0-9_]/g, "") + ". You can go back to Axion.");
  }
  if (step === "poll") {
    const body = await readJson(request, 2048).catch(() => ({}));
    const key = typeof body.state === "string" ? body.state : "";
    if (!/^[a-z0-9]{24,64}$/.test(key)) return json({ error: "Not found" }, 404);
    const row = await env.DB.prepare("SELECT token, name FROM discord_logins WHERE state = ? AND created > ?").bind(key, Date.now() - 600000).first();
    if (!row) return json({ pending: true });
    await env.DB.prepare("DELETE FROM discord_logins WHERE state = ?").bind(key).run();
    return json({ token: row.token, name: row.name });
  }
  return json({ error: "Not found" }, 404);
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const path = url.pathname;
    const sign = path.match(/^\/auth\/(register|login|me|logout)$/);
    if (sign) {
      if (request.method !== "POST") return new Response(null, { status: 405, headers: { allow: "POST" } });
      let body;
      try {
        body = (await readJson(request, 4096)) ?? {};
      } catch {
        return json({ error: "Could not read the request." }, 400);
      }
      const answer = await account(env, request, sign[1], body);
      // "soft" asks for 200 even on a refusal, because some phones hide the reason otherwise.
      return body.soft === true && !answer.ok ? new Response(answer.body, { status: 200, headers: answer.headers }) : answer;
    }
    const dis = path.match(/^\/auth\/discord\/(start|callback|poll)$/);
    if (dis) {
      const wants = dis[1] === "poll" ? "POST" : "GET";
      if (request.method !== wants) return new Response(null, { status: 405, headers: { allow: wants } });
      return discord(env, request, url, dis[1]);
    }
    const room = path.match(/^\/live\/([a-z0-9]{12,40})\/sync$/);
    if (room) {
      if (request.method !== "POST") return new Response(null, { status: 405, headers: { allow: "POST" } });
      let body;
      try {
        body = await readJson(request, LIVE_MAX + 4096);
      } catch {
        return json({ error: "Could not read the request, or the scene is too large." }, 400);
      }
      return live(env, room[1], body ?? {});
    }
    const match = path.match(/^\/(mcp|app)\/([A-Za-z0-9_-]{32,128})(\/poll)?$/);
    if (!match || (match[1] === "app") !== Boolean(match[3])) {
      return new Response("Axion MCP server", { status: path === "/" ? 200 : 404 });
    }
    // No server-sent stream, so GET and DELETE aren't offered.
    if (request.method !== "POST") return new Response(null, { status: 405, headers: { allow: "POST" } });

    let body;
    try {
      body = await readJson(request);
    } catch {
      return fail(null, -32700, "Could not read the request", 400);
    }
    const session = await sha256(match[2]);
    return match[1] === "mcp" ? mcp(env, session, body) : poll(env, session, body ?? {});
  },
};
