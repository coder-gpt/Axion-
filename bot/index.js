// The Axion Discord bot. Runs anywhere with Node 18+, for example Termux.
// Settings come from a file called .env next to this one (see .env.example). Never share it.
import { readFileSync } from "node:fs";
import { Client, GatewayIntentBits, REST, Routes, SlashCommandBuilder, MessageFlags } from "discord.js";

const env = { ...process.env };
try {
  for (const line of readFileSync(new URL("./.env", import.meta.url), "utf8").split("\n")) {
    const m = line.match(/^\s*([A-Z_]+)\s*=\s*(.*?)\s*$/);
    if (m && !(m[1] in env)) env[m[1]] = m[2].replace(/^["']|["']$/g, "");
  }
} catch {}

const CLIENT_ID = "1582670785263444042";
const REPOSITORY = "coder-gpt/Axion-";
const WORKFLOWS = { android: "release.yml", windows: "windows.yml" };
const { DISCORD_TOKEN, OWNER_ID, GITHUB_TOKEN, GUILD_ID } = env;
if (!DISCORD_TOKEN || !OWNER_ID) {
  console.error("Missing DISCORD_TOKEN or OWNER_ID. Fill in bot/.env first.");
  process.exit(1);
}

const commands = [
  new SlashCommandBuilder()
    .setName("echo")
    .setDescription("Make the bot say something")
    .addStringOption((o) => o.setName("text").setDescription("What to say").setRequired(true).setMaxLength(1900)),
  new SlashCommandBuilder()
    .setName("run-workflow")
    .setDescription("Owner only: start a release")
    .addStringOption((o) =>
      o.setName("platform").setDescription("Which release").setRequired(true).addChoices({ name: "Android", value: "android" }, { name: "Windows", value: "windows" }),
    ),
].map((c) => c.toJSON());

const client = new Client({ intents: [GatewayIntentBits.Guilds] });

client.once("clientReady", async () => {
  const rest = new REST().setToken(DISCORD_TOKEN);
  // A server id makes the commands appear at once; without it they can take up to an hour.
  const route = GUILD_ID ? Routes.applicationGuildCommands(CLIENT_ID, GUILD_ID) : Routes.applicationCommands(CLIENT_ID);
  await rest.put(route, { body: commands });
  console.log(`Ready as ${client.user.tag}. Commands registered ${GUILD_ID ? "in your server" : "everywhere"}.`);
});

client.on("interactionCreate", async (i) => {
  if (!i.isChatInputCommand()) return;
  try {
    if (i.commandName === "echo") {
      // Mentions are switched off, so /echo can't be used to ping everyone.
      await i.reply({ content: i.options.getString("text", true), allowedMentions: { parse: [] } });
    } else if (i.commandName === "run-workflow") {
      if (i.user.id !== OWNER_ID) return void (await i.reply({ content: "Only the owner can run workflows.", flags: MessageFlags.Ephemeral }));
      if (!GITHUB_TOKEN) return void (await i.reply({ content: "The bot has no GITHUB_TOKEN yet.", flags: MessageFlags.Ephemeral }));
      const platform = i.options.getString("platform", true);
      await i.deferReply({ flags: MessageFlags.Ephemeral });
      const sent = await fetch(`https://api.github.com/repos/${REPOSITORY}/actions/workflows/${WORKFLOWS[platform]}/dispatches`, {
        method: "POST",
        headers: { authorization: `Bearer ${GITHUB_TOKEN}`, accept: "application/vnd.github+json", "x-github-api-version": "2022-11-28", "user-agent": "axion-bot" },
        body: JSON.stringify({ ref: "main", inputs: { publish: "true" } }),
      });
      await i.editReply(sent.status === 204 ? `Started the ${platform} release: https://github.com/${REPOSITORY}/actions` : `GitHub said no (${sent.status}). Check GITHUB_TOKEN.`);
    }
  } catch (e) {
    console.error(e);
  }
});

client.login(DISCORD_TOKEN);
