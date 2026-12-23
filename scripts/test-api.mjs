// Uses the API the way docs/API.md describes, against a throwaway server: it makes an account.
//   node scripts/test-api.mjs http://127.0.0.1:8799
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { turn as puzzle } from "../server/site/turn.js";

const server = process.argv[2];
const call = async (method, path, token, body) => {
  const r = await fetch(server + path, {
    method,
    headers: { "content-type": "application/json", ...(token && { authorization: `Bearer ${token}` }) },
    body: body && JSON.stringify(body),
  });
  return [r.status, await r.json()];
};

const name = `Api${Date.now() % 1e9}`;
const [, { token }] = await call("POST", "/api/accounts", null, { name, password: "correct horse" });
const [, made] = await call("POST", "/api/keys", token, { label: "test bot" });
assert.match(made.key, /^rally_[0-9a-f]{64}$/);
assert.deepEqual(await call("GET", "/api/me", made.key), [200, { name, program: true }]);
assert.equal((await call("GET", "/api/keys", made.key))[0], 403, "a key can't manage keys");
assert.equal((await call("GET", "/api/keys"))[0], 401);
const [, { keys }] = await call("GET", "/api/keys", token);
assert.equal(keys.length, 1);
assert.ok(!JSON.stringify(keys).includes(made.key), "the key isn't shown again");

// Two copies of the example bot play each other.
const play = (key, ...args) => {
  const p = spawn("node", ["examples/bot.mjs", ...args], { env: { ...process.env, RALLY_SERVER: server, RALLY_KEY: key } });
  p.text = "";
  for (const s of [p.stdout, p.stderr]) s.on("data", (d) => (p.text += d));
  p.ended = new Promise((done) => p.on("close", done));
  return p;
};
const bot = (...args) => play(made.key, ...args);
const until = async (f) => {
  for (let i = 0; i < 500; i++) {
    const got = f();
    if (got) return got;
    await new Promise((r) => setTimeout(r, 20));
  }
  throw new Error("waited too long");
};
const host = bot("create");
const code = await until(() => host.text.match(/In room (\w+)/)?.[1]);
const guest = bot("join", code);
assert.deepEqual(await Promise.all([host.ended, guest.ended]), [0, 0], host.text + guest.text);
for (const p of [host, guest]) {
  assert.match(p.text, /Won|Lost|Drew/);
  assert.doesNotMatch(p.text, /Server:/);
}
console.log(`bots: ${host.text.trim().split("\n").pop()} / ${guest.text.trim().split("\n").pop()}`);

// Ranked: two accounts find each other, twice.
const [, other] = await call("POST", "/api/accounts", null, { name: `${name}b`, password: "correct horse" });
const [, key2] = await call("POST", "/api/keys", other.token, { label: "rival" });
const rivals = [bot("ranked", "2"), play(key2.key, "ranked", "2")];
await Promise.all(rivals.map((p) => p.ended));
for (const p of rivals) assert.equal(p.text.match(/Rating \d+ -> \d+/g)?.length, 2, p.text);
const [, ladder] = await call("GET", "/api/ladder");
const mine = ladder.bots.filter((r) => r.name.startsWith(name));
assert.equal(mine.length, 2);
for (const r of mine) assert.equal(r.wins + r.losses + r.draws, 2);
assert.ok(rivals[0].text.trim().endsWith(`-> ${mine.find((r) => r.name === name).rating}`));
assert.deepEqual(ladder.people, []);
console.log(`ranked: ${JSON.stringify(mine)}`);

// One that never answers is played for when its second is up, all the way to the end.
const seen = [];
const ws = new WebSocket(server.replace("http", "ws") + "/ws");
ws.onmessage = ({ data }) => seen.push(JSON.parse(data));
const got = (t) => until(() => seen.find((m) => m.t === t));
await got("hello");
const send = (m) => ws.send(JSON.stringify(m));
send({ t: "queue" });
assert.match((await got("error")).msg, /Sign in/);
send({ t: "auth", token: made.key });
await got("account");
send({ t: "create", config: { map: 1, mode: 2, turns: 4, clock: 1, bank: 10 } });
await got("joined");
send({ t: "bot", seat: 1, doctrine: { name: "Dummy" } });
send({ t: "start" });
const turn = await got("turn");
assert.ok(turn.left_ms > 900 && turn.left_ms <= 1000 && turn.bank_ms > 9900);
assert.equal(turn.hand.length, 10);
await got("finished");
assert.equal(seen.filter((m) => m.t === "turn").at(-1).bank_ms < 9000, true);
ws.close();

// The front page's little puzzle: the obvious plan fails, and there are ways round it.
const ends = (cards) => [...puzzle(cards)].at(-1).what;
assert.equal(ends(["Move 3", "Move 2"]), "fell");
assert.equal([...puzzle(["Move 3", "Move 2"], [])].at(-1).what, "won", "it would work without the rival");
assert.equal(ends(["Move 3", "Move 1", "Move 1"]), "won");

// Hosted: the server runs the bot.
const python = readFileSync("examples/bot.py", "utf8");
const bot1 = (method, body, path = "/api/bot") => call(method, path, made.key, body);
assert.equal((await bot1("GET"))[0], 404);
assert.equal((await call("PUT", "/api/bot", null, { code: python }))[0], 401);
let [status, r] = await bot1("PUT", { code: "def think(game):\n    print('here')\n    return game['oops']\n" });
assert.equal(status, 400);
assert.match(r.error, /line 3[\s\S]*KeyError[\s\S]*here/, r.error);
assert.equal((await bot1("PUT", { ranked: true }))[0], 404, "nothing was saved");
assert.equal((await bot1("PUT", { code: "#" + "x".repeat(70000) }))[0], 400);
assert.deepEqual(await bot1("PUT", { code: python }), [200, { saved: 1, version: 1, ranked: false }]);
const tests = await Promise.all([0, 1, 2].map((mode) => bot1("POST", { mode, map: mode }, "/api/bot/test")));
for (const [s, t] of tests) {
  assert.equal(s, 200);
  assert.deepEqual(t.problems, []);
  assert.match(t.result, /won|lost|draw/);
}
console.log(`hosted tests: ${tests.map(([, t]) => `${t.result} ${t.score.join("-")} in ${t.slowest_ms} ms`).join(", ")}`);
// What the block editor starts people with has to work too.
const [, blocks] = await call("POST", "/api/bot/test", token, { code: readFileSync("examples/blocks.py", "utf8"), matches: 18 });
assert.deepEqual(blocks.problems, []);
const [, every] = await call("POST", "/api/bot/test", token, { code: readFileSync("scripts/editor/every-block.py", "utf8"), matches: 18 });
assert.deepEqual(every.problems, []);
// What the blocks remember about enemies has to agree with the match.
const spy = `${readFileSync("scripts/editor/every-block.py", "utf8")}
inner = think
def think(g):
    orders = inner(g)
    print('SPY', [[enemy_used(w, 'guard') + enemy_used(w, 'blast'), enemy_number(w, 'destroyed'), enemy_number(w, 'health')] for w in ('enemy0', 'enemy1', 'enemy2')])
    return orders
`;
const [, spied] = await call("POST", "/api/bot/test", token, { code: spy, mode: 0, map: 2 });
assert.deepEqual(spied.problems, []);
const reports = [...spied.printed.matchAll(/SPY (.*)/g)].map((m) => JSON.parse(m[1]));
assert.equal(reports.length, spied.turns.length);
reports.forEach((report, i) => {
  const past = spied.turns.slice(0, i), seat = 1 - spied.you;
  assert.deepEqual(report, [0, 1, 2].map((kind) => {
    const id = seat * 3 + kind, robot = (i ? past.at(-1).state : spied.start).robots[id];
    return [past.flatMap((t) => t.orders[seat][kind]).filter((s) => ["guard", "blast"].includes(s?.a)).length,
      past.flatMap((t) => t.events).filter((e) => e.t === "die" && e.id === id).length, robot.alive ? robot.hp : 0];
  }), `turn ${i + 1}`);
});
const tag = (await fetch(server + "/bots/blocks.js")).headers.get("etag");
assert.equal((await fetch(server + "/bots/blocks.js", { headers: { "if-none-match": `W/${tag}` } })).status, 304);
console.log(`blocks: ${blocks.wins} won, ${blocks.losses} lost, ${blocks.draws} drawn, slowest ${blocks.slowest_ms} ms`);
const bad = "def think(game):\n    return [] if game['turn'] == 1 else 1 / 0\n"; // gets past the check, then breaks
[status, r] = await bot1("POST", { code: bad }, "/api/bot/test");
assert.deepEqual([r.result, r.problems.map((p) => p.turn)], ["stopped", [2, 3, 4]]);

// Versions, side by side.
const idle = "def think(game):\n    print('secret plan')\n    return []\n";
assert.deepEqual((await bot1("PUT", { code: idle, note: "does nothing", play: false }))[1], { saved: 2, version: 1, ranked: false });
[status, r] = await bot1("POST", { version: 1, opponent: { version: 2 }, matches: 18 }, "/api/bot/test");
assert.equal(status, 200, r.error);
assert.equal(r.matches.length, 18);
assert.equal(new Set(r.matches.map((m) => `${m.map}${m.mode}${m.you}`)).size, 18, "every board and mode, from both sides");
assert.ok(r.wins > r.losses, "playing beats doing nothing");
console.log(`versions: ${r.wins} won, ${r.losses} lost, ${r.draws} drawn against doing nothing`);
[, r] = await bot1("POST", { version: 1, opponent: { version: 1 }, matches: 2, mode: 0, map: 0 }, "/api/bot/test");
assert.deepEqual([r.wins, r.losses], [r.losses, r.wins], "against itself, the same cards from both sides even out");
assert.equal((await bot1("POST", { version: 9 }, "/api/bot/test"))[0], 404);
assert.deepEqual((await bot1("PUT", { version: 2 }))[1], { saved: null, version: 2, ranked: false });
assert.equal((await bot1("GET", undefined, "/api/bot/versions/2"))[1].code, idle);
assert.equal((await call("GET", "/api/bot/versions/2", key2.key))[0], 404, "versions are private");
const spar = () => call("POST", "/api/bot/test", key2.key, { code: python, opponent: { player: name } });
assert.equal((await spar())[0], 404, "not in ranked play");
await bot1("PUT", { ranked: true });
[status, r] = await spar();
assert.equal(status, 200, r.error);
assert.ok(!JSON.stringify(r).includes("secret plan"), "what a rival prints stays private");
await bot1("PUT", { version: 1, ranked: false });

// It comes to a room, plays, and leaves when the person does.
{
  const seen = [];
  const ws = new WebSocket(server.replace("http", "ws") + "/ws");
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    seen.push(m);
    if (m.t === "turn") ws.send(JSON.stringify({ t: "orders", turn: m.turn, orders: [] }));
    if (m.t === "reveal") ws.send(JSON.stringify({ t: "done", turn: m.turn }));
  };
  await until(() => seen.find((m) => m.t === "hello"));
  ws.send(JSON.stringify({ t: "create", name: "Visitor", config: { map: 0, mode: 0, turns: 4 } }));
  const { code } = await until(() => seen.find((m) => m.t === "joined"));
  assert.equal((await bot1("POST", { code: "ZZZZ" }, "/api/bot/join"))[0], 409);
  assert.equal((await bot1("POST", { code }, "/api/bot/join"))[0], 200);
  await until(() => seen.find((m) => m.t === "room" && m.seats[1].name === name && m.seats[1].program));
  ws.send(JSON.stringify({ t: "start" }));
  await until(() => seen.find((m) => m.t === "finished"));
  const moves = seen.filter((m) => m.t === "reveal").flatMap((m) => m.orders[1].flat()).filter((o) => o?.c !== undefined);
  assert.ok(moves.length > 5, "it played its cards");
  ws.close();
}

// Two of them play ranked matches by themselves. The one that breaks is taken out.
assert.equal((await call("PUT", "/api/bot", key2.key, { code: bad }))[0], 200);
const before = (await call("GET", `/api/matches?name=${name}`))[1].matches.length;
await bot1("PUT", { ranked: true });
await call("PUT", "/api/bot", key2.key, { ranked: true });
let latest;
for (let i = 0; i < 400 && !latest; i++) {
  const { matches } = (await call("GET", `/api/matches?name=${name.toLowerCase()}`))[1];
  if (matches.length > before) latest = matches[0];
  await new Promise((r) => setTimeout(r, 100));
}
assert.ok(latest, "they found each other");
await bot1("PUT", { ranked: false });
const [, replay] = await call("GET", `/api/matches/${latest.id}`);
assert.deepEqual(replay.players, latest.players);
assert.ok(replay.turns.length > 2 && replay.turns[0].events.length > 5 && replay.board.length === 11);
assert.equal(replay.start.robots.length, 6);
for (const page of ["/", "/puzzles", "/puzzles/puzzles.js", "/puzzles/puzzles.css", "/puzzles/set.js", "/puzzles/solver.js", "/engine.js", "/engine.wasm", "/bots/local.js", "/bots/python/python.js", "/bots/python/worker.js", "/bots", "/bots/bots.js", "/bots/bots.css", "/bots/editor.js", "/bots/example.py", "/bots/blocks.js", "/bots/media/sprites.svg", "/docs/board.js", "/home.js", "/turn.js", "/media/match.mp4", "/docs", "/docs/api", "/docs/api.md", "/docs/viewer.js", "/docs/sample.json"]) {
  const r = await fetch(server + page);
  assert.equal(r.status, 200, page);
  await r.arrayBuffer(); // a body left unread keeps the connection, and this script, going
}
let broken; // noted just after the result is
for (let i = 0; i < 30 && broken?.ranked !== false; i++) {
  [, broken] = await call("GET", "/api/bot", key2.key);
  await new Promise((r) => setTimeout(r, 100));
}
assert.equal(broken.ranked, false);
assert.match(broken.problem, /Taken out of ranked play[\s\S]*ZeroDivisionError/);
const [, mineNow] = await bot1("GET");
assert.equal(mineNow.problem, null);
const [v2, v1] = mineNow.versions;
assert.deepEqual([v2.note, v1.version], ["does nothing", 1]);
assert.ok(v1.wins + v1.losses + v1.draws >= 1, "ranked results go on the version's record");
assert.equal((await bot1("DELETE"))[0], 200);
console.log(`hosted ranked: ${latest.players.join(" v ")}, ${replay.turns.length} turns, winner ${latest.winner}`);

assert.equal((await call("DELETE", `/api/keys/${made.id}`, token))[0], 200);
assert.equal((await call("GET", "/api/me", made.key))[0], 401, "a deleted key stops working");
console.log("API ok");
