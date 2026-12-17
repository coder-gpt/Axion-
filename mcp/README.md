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

## Live rooms (editing together, with chat)

The same Worker also serves `POST /live/<room code>/sync`. To turn it on:

1. Run the new tables in `schema.sql` against your D1 database (Cloudflare dashboard, D1, your database, Console; it is safe to run the whole file again).
2. Paste the new `worker.js` into the Worker ("Edit code") and deploy.

The room code is the only secret. Rooms unused for a week are deleted, a scene may be up to 900 KB, and presence is written at most every 5 seconds per person to stay inside the free plan. `node test.mjs <url>` covers rooms too.

## Accounts and Discord sign-in

The Worker also serves `POST /auth/register`, `/auth/login`, `/auth/me` and `/auth/logout`
(JSON in, JSON out), and the Discord flow `GET /auth/discord/start`, `GET /auth/discord/callback`
and `POST /auth/discord/poll`. Passwords are PBKDF2-SHA256 hashes with a salt; sessions are stored
as SHA-256 hashes of a random token. Wrong guesses are limited per name and per address.

To turn it on, run the new tables in `schema.sql` (safe to run again), deploy the new `worker.js`, then for Discord:

1. In the Discord developer portal, open the application (client id `1582670785263444042`), OAuth2, and add this redirect: `https://<your worker>/auth/discord/callback`.
2. Give the Worker the application's **client secret** as a secret named `DISCORD_CLIENT_SECRET` (Cloudflare dashboard, Worker, Settings, Variables and Secrets, Add, type Secret). Never put it in the code or in chat.

Without the secret, username and password still work and the Discord button says it isn't set up.
