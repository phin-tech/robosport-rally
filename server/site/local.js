// Test matches played in the browser: the server's rules, and the same Python. Takes and gives what
// POST /api/bot/test does, and has to be kept in step with `test` in server/src/hosted.rs.

import * as engine from "/engine.js";

const MODES = ["rally", "salvage", "survival"];
const TURNS = 12;

/** The same numbers again for the same seed, so a pair of matches gets the same cards. */
function numbers(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return 1 + (((t ^ (t >>> 14)) >>> 0) % 0x7ffffffe);
  };
}

async function match(python, sides, you, map, mode, seed) {
  for (const s of sides) {
    s.bot = s.code === null ? null : await python.bot(s.code);
    s.printed = s.bot?.printed ?? "";
    s.last = null;
    s.failed = 0;
  }
  const next = numbers(seed);
  const { board, state: start } = engine.ask({ do: "start", map, mode, turns: TURNS });
  let state = start;
  const turns = [];
  while (!state.over && sides[0].failed < 3) {
    const { turn } = state;
    const hands = [0, 1].map(() => engine.ask({ do: "deal", seed: next() }));
    const orders = [];
    for (const [i, s] of sides.entries()) {
      const seat = i === 0 ? you : 1 - you, plan = next();
      if (s.bot) {
        try {
          const r = await s.bot.think({ map, mode: MODES[mode], turns: TURNS, board, you: seat, last: s.last, turn, hand: hands[seat], state });
          s.slowest = Math.max(s.slowest, r.ms);
          s.printed += r.printed;
          orders[seat] = r.orders;
          continue;
        } catch (e) {
          if (!(e instanceof python.BotError)) throw e;
          s.failed++;
          s.problems.push({ turn, error: e.message });
        }
      }
      orders[seat] = engine.ask({ do: "plan", seat, hand: hands[seat], doctrine: null, seed: plan });
    }
    const shown = engine.ask({ do: "turn", orders, hands });
    for (const s of sides) s.last = { orders: shown.orders, hands: shown.hands, events: shown.events };
    turns.push(shown);
    state = shown.state;
  }
  const result = !state.over ? "stopped" : state.winner < 0 ? "draw" : state.winner === you ? "won" : "lost";
  return { map, mode, you, result, score: [state.score[you], state.score[1 - you]], board, start, turns };
}

/** `opponent` may have `code`. Without it, that's the built-in bot. `progress` hears how many matches are done. */
export async function test({ code, opponent = {}, matches = 1, map, mode }, progress = () => {}) {
  const python = await import("/bots/python/python.js");
  await Promise.all([python.ready(), engine.ready()]).catch((e) => {
    console.error(e);
    throw new Error("Python didn't load. Check your connection and try again.");
  });
  const side = (c) => ({ code: c ?? null, slowest: 0, problems: [] });
  const sides = [side(code), side(opponent.code)];
  const played = [];
  let seed = 0;
  try {
    for (let i = 0; i < matches; i++) {
      if (i % 2 === 0) seed = Math.floor(Math.random() * 2 ** 32);
      const m = await match(python, sides, i % 2, map ?? Math.floor(i / 6) % 3, mode ?? Math.floor(i / 2) % 3, seed);
      played.push(m);
      progress(played.length);
      await Promise.all(sides.map((s) => s.bot?.close()));
      if (m.result === "stopped") break;
    }
  } finally {
    await Promise.all(sides.map((s) => s.bot?.close()));
  }
  const count = (r) => played.filter((m) => m.result === r).length;
  const out = { wins: count("won"), losses: count("lost"), draws: count("draw"), slowest_ms: sides[0].slowest, problems: sides[0].problems };
  if (sides[1].code !== null) out.opponent = { slowest_ms: sides[1].slowest, failed: sides[1].problems.length, problems: sides[1].problems };
  return matches === 1
    ? { ...out, ...played[0], printed: sides[0].printed }
    : { ...out, matches: played.map(({ map: a, mode: b, you, result, score }) => ({ map: a, mode: b, you, result, score })) };
}
