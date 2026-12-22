// Uses the API the way docs/API.md describes, against a throwaway server: it makes an account.
//   node scripts/test-api.mjs http://127.0.0.1:8799
import assert from "node:assert/strict";
import { spawn } from "node:child_process";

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

assert.equal((await call("DELETE", `/api/keys/${made.id}`, token))[0], 200);
assert.equal((await call("GET", "/api/me", made.key))[0], 401, "a deleted key stops working");
console.log("API ok");
