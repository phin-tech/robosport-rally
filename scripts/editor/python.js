// Runs a bot's Python in the browser, in the same Monty and under the same limits as sandbox/src/main.rs.
// build.sh bundles it with Monty's client. The interpreter itself comes from scripts/get-monty-web.sh.
import { Monty } from "@pydantic/monty/wasm";

const PRINTED = 4000;
const ANSWER = 16_000;
const TURN = "import json as _rally_json\n_rally_json.dumps(think(_rally_json.loads(_rally_game)))";
const CONFIG = { scriptName: "bot.py", limits: { maxFeedDurationSecs: 1, maxMemory: 32 << 20, maxRecursionDepth: 200 }, osPolicy: { sleep: "zero" } };

let pool = null;
/** Downloads Python, the first time. */
export function ready() {
  pool ??= Monty.create({ workerUrl: "/bots/python/worker.js", maxProcesses: 3, maxCheckoutsPerWorker: 1 }).catch((e) => {
    pool = null;
    throw e;
  });
  return pool;
}

/** The bot did something wrong. Any other error is ours. */
export class BotError extends Error {}

const kind = (e) => e?.typeName ?? /^(\w+)/.exec(e?.message ?? "")?.[1];
function explain(e) {
  if (typeof e?.display !== "function") throw e;
  let text;
  try { text = e.display("traceback"); } catch { text = e.message; }
  return new BotError((/Crashed|Timeout/.test(e.constructor.name) ? "Took too long and was stopped." : text).slice(0, PRINTED));
}

/** One bot, for one match. Its globals last until `close`. */
export async function bot(code) {
  let session = null;
  let printed = "";
  const printCallback = (_, text) => { printed = (printed + text).slice(0, PRINTED); };
  const take = () => { const all = printed; printed = ""; return all; };
  const withPrinted = (e) => {
    const all = take().trimEnd();
    return e instanceof BotError && all ? new BotError(`${e.message}\nIt printed:\n${all}`) : e;
  };

  async function start() {
    session = await (await ready()).checkout(CONFIG);
    try {
      await session.feedRun(code, { printCallback });
    } catch (e) {
      throw explain(e);
    }
    try {
      await session.feedRun("think", { printCallback });
    } catch {
      throw new BotError("Your code has to define a function called think(game).");
    }
  }

  const close = async () => {
    const old = session;
    session = null;
    await old?.close().catch(() => {});
  };

  const self = {
    printed: "",
    close,
    /** Gives {orders, ms, printed}, or throws a BotError. */
    async think(game) {
      try {
        if (!session) await start(); // it ran out of time or memory, and lost its globals
        const began = performance.now();
        let text;
        try {
          text = await session.feedRun(TURN, { inputs: { _rally_game: JSON.stringify(game) }, printCallback });
        } catch (e) {
          if (["TimeoutError", "MemoryError"].includes(kind(e)) || !kind(e) || /Crashed/.test(e.constructor.name)) await close();
          throw explain(e);
        }
        const ms = Math.round(performance.now() - began);
        if (text.length > ANSWER) throw new BotError("think() returned too much. It should be a list of three lists of five orders.");
        try {
          return { orders: JSON.parse(text), ms, printed: take() };
        } catch (e) {
          throw new BotError(`think() returned bad orders: ${e.message}`);
        }
      } catch (e) {
        throw withPrinted(e);
      }
    },
  };
  try {
    await start();
  } catch (e) {
    await close();
    throw withPrinted(e);
  }
  self.printed = take();
  return self;
}
