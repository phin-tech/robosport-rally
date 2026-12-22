// Tries to break out of the sandbox, hang it and fill it up.
//   node scripts/test-sandbox.mjs 127.0.0.1:8789
import assert from "node:assert/strict";
import net from "node:net";
import { createInterface } from "node:readline";

const [host, port] = process.argv[2].split(":");
const open = async () => {
  const socket = net.connect(Number(port), host);
  const lines = createInterface({ input: socket })[Symbol.asyncIterator]();
  const ask = async (m) => {
    socket.write(JSON.stringify(m) + "\n");
    return JSON.parse((await lines.next()).value);
  };
  return { ask, close: () => socket.destroy() };
};
/** Runs a bot's code, then one turn of it. */
const once = async (code, game = {}) => {
  const s = await open();
  const started = await s.ask({ code });
  const r = started.error ? started : await s.ask({ game });
  s.close();
  return r;
};
const inThink = (body) => `def think(game):\n${body.split("\n").map((l) => "    " + l).join("\n")}\n`;

const checks = {
  async "plays, prints and remembers"() {
    const s = await open();
    assert.equal((await s.ask({ code: "seen = []\n" + inThink("seen.append(game['turn'])\nprint('hi', len(seen))\nreturn [[{'c': len(seen)}, None], [], []]") })).ok, true);
    await s.ask({ game: { turn: 1 } });
    const r = await s.ask({ game: { turn: 2 } });
    assert.deepEqual([r.orders, r.printed], [[[{ c: 2 }, null], [], []], "hi 2\n"]);
    s.close();
  },
  async "an endless loop is stopped, and the next turn works"() {
    const s = await open();
    await s.ask({ code: inThink("while game['spin']:\n    pass\nreturn 1") });
    const began = Date.now();
    assert.match((await s.ask({ game: { spin: true } })).error, /TimeoutError|too long/);
    assert.ok(Date.now() - began < 3500);
    assert.equal((await s.ask({ game: { spin: false } })).orders, 1);
    s.close();
  },
  async "memory bombs"() {
    for (const bomb of ["x = [0] * 10**9", "x = 'a' * 10**10", "x = []\nwhile True:\n    x.append('y' * 100000 + str(len(x)))", "x = 9 ** 9 ** 9"]) {
      assert.match((await once(inThink(bomb))).error, /MemoryError|OverflowError|TimeoutError|too long|crashed/, bomb);
    }
  },
  async "deep recursion"() {
    assert.match((await once("def f(n):\n    return f(n + 1)\n" + inThink("return f(0)"))).error, /RecursionError/);
    assert.ok((await once(inThink("return " + "[".repeat(5000) + "]".repeat(5000)))).error);
  },
  async "no files, environment, network, processes or modules from outside"() {
    const tries = [
      "return open('/etc/passwd').read()", "import pathlib\nreturn pathlib.Path('/etc/passwd').read_text()",
      "import pathlib\npathlib.Path('/tmp/x').write_text('x')\nreturn 1", "import os\nreturn os.listdir('/')", "import os\nreturn os.getenv('PATH')",
      "import os\nreturn dict(os.environ)", "import socket\nreturn 1", "import subprocess\nreturn 1", "import ctypes\nreturn 1",
      "import urllib.request\nreturn 1", "return __import__('os').system('id')", "return ().__class__.__bases__[0].__subclasses__()",
    ];
    for (const t of tries) {
      const r = await once(inThink(t));
      assert.ok(r.error, `${t} gave ${JSON.stringify(r)}`);
    }
  },
  async "sleeping doesn't hold anyone up"() {
    const began = Date.now();
    await once(inThink("import time\nfor i in range(50):\n    time.sleep(10)\nreturn 1"));
    assert.ok(Date.now() - began < 3500);
  },
  async "too much printed or returned"() {
    assert.ok((await once(inThink("for i in range(100000):\n    print('x' * 100)\nreturn 1"))).printed.length <= 4000);
    assert.match((await once(inThink("return 'x' * 100000"))).error, /too much/);
    assert.match((await once(inThink("return {1, 2}"))).error, /TypeError/);
  },
  async "useful errors"() {
    assert.match((await once("x = 1")).error, /has to define/);
    assert.match((await once("def think(game)\n  return 1")).error, /SyntaxError/);
    const e = (await once(inThink("return game['nope']"))).error;
    assert.match(e, /line 2/);
    assert.match(e, /KeyError/);
  },
};
const results = await Promise.all(Object.entries(checks).map(async ([name, check]) => {
  try { await check(); return true; } catch (e) { console.log(`FAIL ${name}: ${e.message}`); return false; }
}));
// Everything above was cleaned up after, so there's room for a full house, and one more waits its turn.
const all = await Promise.all(Array.from({ length: 10 }, open));
for (const s of all) assert.equal((await s.ask({ code: inThink("return 1") })).ok, true);
const extra = await open();
assert.match((await extra.ask({ code: inThink("return 1") })).error, /places for running bots are taken/);
for (const s of [...all, extra]) s.close();
console.log(`sandbox: ${results.filter(Boolean).length} of ${results.length} checks passed`);
process.exit(results.every(Boolean) ? 0 : 1);
