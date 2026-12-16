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
const PROTOCOLS = ["2025-11-25", "2025-06-18", "2025-03-26"];

const MATERIALS = ["Plastic", "SmoothPlastic", "Neon", "Wood", "Concrete", "Brick", "Metal", "Grass", "Ice", "Glass"];
const COMPONENTS = ["PointLight", "SpotLight", "Sound", "Fire", "Smoke", "Sparkles", "Particles", "Magic", "Rain", "Snow", "Script"];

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

async function readJson(request) {
  const body = await request.text();
  if (body.length > MAX_BODY) throw new Error("too large");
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

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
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
