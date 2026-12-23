// Checks the rules compiled for browsers: they play like the server, the puzzles can be solved in as few slots as
// they claim, and nonsense is refused. With a server's address, it plays test matches there and replays them here.
//   node scripts/test-engine.mjs [http://127.0.0.1:8791]
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { ask, ready } from "../server/site/engine.js";
import { PUZZLES } from "../server/site/set.js";

await ready(readFileSync(new URL("../server/site/engine.wasm", import.meta.url)));

assert.equal(new Set(PUZZLES.map((p) => p.name)).size, PUZZLES.length);
for (const puzzle of PUZZLES) {
  const r = ask({ do: "solve", puzzle, budget: 1e6 });
  assert(r.all && r.slots === puzzle.par, `${puzzle.name}: ${JSON.stringify(r)}`);
  const run = (orders) => ask({ do: "puzzle", puzzle, orders });
  assert(run(r.orders).solved, puzzle.name);
  assert(!run(null).solved, puzzle.name);
  assert.deepEqual(run(r.orders), run(r.orders));
}

const good = PUZZLES[0];
const [square] = good.you[0];
for (const [bad, why] of [
  [null, /goal/], [{ ...good, goal: "x" }, /goal/], [{ ...good, board: ["."] }, /board/], [{ ...good, board: good.board.map((r) => r.replace("1", "é")) }, /board/],
  [{ ...good, board: good.board.map((r) => r.replace("1", "2")) }, /gaps/], [{ ...good, you: [null, null, null] }, /red robot/],
  [{ ...good, you: [[1e9, 1], null, null] }, /off the board/], [{ ...good, you: [[-1, 1], null, null] }, /off the board/], [{ ...good, you: [[square, 9], null, null] }, /nowhere/],
  [{ ...good, crates: [square] }, /standing/], [{ ...good, hand: ["zap"] }, /card/], [{ ...good, hand: Array(11).fill("move1") }, /too many/],
  [{ ...good, goal: "destroy" }, /blue robot/], [{ ...good, goal: "scrap" }, /scrap/],
]) assert.throws(() => ask({ do: "puzzle", puzzle: bad, orders: null }), why);
assert(!ask({ do: "puzzle", puzzle: good, orders: [[{ c: 99 }, { a: "blast" }, "x"], 7] }).solved);

// The server's own matches come out the same here.
const server = process.argv[2];
if (server) {
  const send = async (path, body, key) => {
    const r = await fetch(server + path, { method: "POST", headers: { "content-type": "application/json", ...(key && { authorization: `Bearer ${key}` }) }, body: JSON.stringify(body) });
    assert(r.ok, `${path}: ${r.status} ${await r.clone().text()}`);
    return r.json();
  };
  const { token } = await send("/api/accounts", { name: `Eng${Date.now() % 1e8}`, password: "for the tests" });
  let turns = 0;
  for (const [map, mode] of [[0, 0], [1, 1], [2, 2]]) {
    const m = await send("/api/bot/test", { code: readFileSync(new URL("../examples/bot.py", import.meta.url), "utf8"), map, mode }, token);
    const begun = ask({ do: "start", map, mode, turns: 12 });
    assert.deepEqual([begun.board, begun.state], [m.board, m.start]);
    for (const t of m.turns) {
      assert.deepEqual(ask({ do: "turn", orders: t.orders, hands: t.hands }), t);
      turns++;
    }
  }
  console.log(`The browser's rules played ${turns} of the server's turns the same way`);
}
console.log(`${PUZZLES.length} puzzles, each solved in as few slots as it says`);
