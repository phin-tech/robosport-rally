// Works on a bot that the server runs for you. Needs Node 22 or later and nothing else.
//
//   export RALLY_KEY=rally_...
//   node hosted.mjs test BOT [MODE] [MAP]      one match against a built-in bot (mode and map are 0 to 2)
//   node hosted.mjs compare BOT BOT [MATCHES]  play two against each other, 18 times unless you say
//   node hosted.mjs submit FILE [NOTE]         save it as a new version, which plays from now on
//   node hosted.mjs save FILE [NOTE]           save it as a new version, but keep playing the current one
//   node hosted.mjs use VERSION                go back to an older version, or on to a newer one
//   node hosted.mjs rank | unrank              put it in the ranked queue, or take it out
//   node hosted.mjs join CODE                  send it to a room, to play against it
//   node hosted.mjs show [VERSION]             how it's doing, or the code of a version
//
// A BOT is a file (bot.py), the number of a version you've saved (3), or another player's ranked bot (@name).
//
// RALLY_SERVER picks another server, for example http://127.0.0.1:8788.

import { readFileSync } from "node:fs";

const SERVER = process.env.RALLY_SERVER ?? "https://rally.phin.tech";
const [what, ...args] = process.argv.slice(2);
const read = (file) => readFileSync(file, "utf8");
const bot = (b) => (/^\d+$/.test(b) ? { version: Number(b) } : b.startsWith("@") ? { player: b.slice(1) } : { code: read(b) });

const call = async (method, path, body) => {
  const r = await fetch(SERVER + path, {
    method,
    headers: { authorization: `Bearer ${process.env.RALLY_KEY}`, "content-type": "application/json" },
    body: body && JSON.stringify(body),
  });
  const text = await r.text();
  const answer = text.startsWith("{") ? JSON.parse(text) : { error: text };
  if (!r.ok) {
    console.error(answer.error);
    process.exit(1);
  }
  return answer;
};

const commands = {
  async test(b, mode = 0, map = 0) {
    const r = await call("POST", "/api/bot/test", { ...bot(b), mode: Number(mode), map: Number(map) });
    if (r.printed) console.log(`It printed:\n${r.printed.trimEnd()}`);
    for (const p of r.problems) console.log(`Turn ${p.turn} failed:\n${p.error}`);
    console.log(`${r.result}, ${r.score.join(" to ")} in ${r.turns.length} turns. Slowest turn: ${r.slowest_ms} ms`);
  },
  async compare(a, b, matches = 18) {
    const r = await call("POST", "/api/bot/test", { ...bot(a), opponent: bot(b), matches: Number(matches) });
    const names = ["rally", "salvage", "survival"];
    names.forEach((name, mode) => {
      const of = r.matches.filter((m) => m.mode === mode);
      const count = (x) => of.filter((m) => m.result === x).length;
      if (of.length) console.log(`${name.padEnd(9)} ${count("won")} won, ${count("lost")} lost, ${count("draw")} drawn`);
    });
    for (const p of r.problems.slice(0, 3)) console.log(`${a} failed on turn ${p.turn}:\n${p.error}`);
    if (r.opponent.failed) console.log(`${b} failed ${r.opponent.failed} turns`);
    console.log(`${a} against ${b}: ${r.wins} won, ${r.losses} lost, ${r.draws} drawn`);
  },
  async submit(file, note) {
    console.log(`Saved as version ${(await call("PUT", "/api/bot", { code: read(file), note })).saved}, which plays from now on`);
  },
  async save(file, note) {
    const r = await call("PUT", "/api/bot", { code: read(file), note, play: false });
    console.log(`Saved as version ${r.saved}. Version ${r.version} still plays`);
  },
  use: async (v) => console.log(await call("PUT", "/api/bot", { version: Number(v) })),
  rank: async () => console.log(await call("PUT", "/api/bot", { ranked: true })),
  unrank: async () => console.log(await call("PUT", "/api/bot", { ranked: false })),
  join: async (code) => (await call("POST", "/api/bot/join", { code }), console.log("On its way")),
  async show(version) {
    if (version) return console.log((await call("GET", `/api/bot/versions/${version}`)).code);
    const b = await call("GET", "/api/bot");
    console.log(`Rated ${b.rating}, ${b.ranked ? "playing ranked matches" : "not in the ranked queue"}`);
    if (b.problem) console.log(b.problem);
    for (const v of b.versions) {
      const plays = v.version === b.version ? "plays now " : "";
      console.log(`  version ${v.version}  ${plays}${v.wins} won, ${v.losses} lost, ${v.draws} drawn  ${v.note}`);
    }
    const { name } = await call("GET", "/api/me");
    for (const m of (await call("GET", `/api/matches?name=${encodeURIComponent(name)}`)).matches) {
      const won = m.winner < 0 ? "drew" : m.players[m.winner] === name ? "won" : "lost";
      console.log(`${new Date(m.ended * 1000).toLocaleString()}  ${won} ${m.players.join(" v ")}  ${SERVER}/api/matches/${m.id}`);
    }
  },
};
const needs = { test: 1, compare: 2, submit: 1, save: 1, use: 1, join: 1 };
if (!process.env.RALLY_KEY || !commands[what] || args.length < (needs[what] ?? 0)) {
  console.error("Set RALLY_KEY, and see the top of this file for what it can do.");
  process.exit(2);
}
await commands[what](...args);
