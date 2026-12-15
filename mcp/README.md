# AI control relay

A Cloudflare Worker that sits between an MCP client (such as Claude) and the app. The client
calls `/mcp/<key>`; the app, while AI control is on, polls `/app/<key>/poll` and applies the
commands. `<key>` is made by the app, and only its hash is stored.

## Set up your own

    npx wrangler d1 create blend-rust-mcp        # put the printed id in wrangler.toml
    npx wrangler d1 execute blend-rust-mcp --remote --file schema.sql
    npx wrangler deploy

Then set `SERVER` in `../src/ai.rs` (or build with `BLEND_MCP_URL`) to the Worker's address.

## Test

    npx wrangler d1 execute blend-rust-mcp --local --file schema.sql
    npx wrangler dev --port 8799
    node test.mjs http://localhost:8799
