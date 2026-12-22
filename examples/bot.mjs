// A small bot for Robosport Rally. Needs Node 22 or later and nothing else.
//
//   RALLY_KEY=rally_... node bot.mjs create         make a room, and start when someone joins
//   RALLY_KEY=rally_... node bot.mjs join CODE      join a room and wait for the host to start
//   RALLY_KEY=rally_... node bot.mjs ranked [N]     play N ranked matches, or keep going until stopped
//
// RALLY_SERVER picks another server, for example http://127.0.0.1:8788.
// docs/API.md explains the messages. To write your own, start with think().

const SERVER = process.env.RALLY_SERVER ?? "https://rally.phin.tech";
const DIRS = [[0, -1], [1, 0], [0, 1], [-1, 0]]; // north, east, south, west
const MOVES = {
  uturn: [0, 0, 2], left: [0, 0, 3], right: [0, 0, 1], back: [-1, 0, 0], slidel: [1, 3, 0], slider: [1, 1, 0],
  move1: [1, 0, 0], move2: [2, 0, 0], move3: [3, 0, 0],
}; // steps, which way relative to facing, quarter turns clockwise

/** Orders for one turn. Each robot takes the card that gets it nearest its goal, or else shoots. */
function think({ board, mode, state, hand, you }) {
  const tile = (x, y) => board[y]?.[x] ?? "O"; // off the board is a drop
  const crates = new Set(state.crates.map(([cell]) => cell));
  const solid = (x, y) => "#nesw".includes(tile(x, y)) || crates.has(y * 15 + x);
  const used = new Set();

  const goals = (robot) => {
    if (mode === "rally") {
      const next = String(1 + (state.score[you] % 3));
      return board.flatMap((row, y) => [...row].flatMap((t, x) => (t === next ? [[x, y]] : [])));
    }
    if (mode === "salvage") return state.salvage.map((cell) => [cell % 15, Math.floor(cell / 15)]);
    return state.robots.filter((r) => r.alive && r.seat !== robot.seat).map((r) => [r.x, r.y]);
  };

  return state.robots.filter((r) => r.seat === you).map((robot) => {
    let at = { x: robot.x, y: robot.y, dir: robot.dir };
    let energy = 4;
    const targets = goals(robot);
    const score = ({ x, y, dir }) => {
      const near = Math.min(...targets.map(([gx, gy]) => Math.abs(gx - x) + Math.abs(gy - y)));
      const facing = targets.some(([gx, gy]) => (gx - x) * DIRS[dir][0] + (gy - y) * DIRS[dir][1] > 0);
      return near * 2 - (facing ? 1 : 0);
    };
    return Array.from({ length: 5 }, () => {
      if (!robot.alive) return null;
      let best = null;
      hand.forEach((card, c) => {
        if (used.has(c)) return;
        const end = walk(at, MOVES[card.name], tile, solid);
        if (end && score(end) < (best?.score ?? score(at))) best = { c, end, score: score(end) };
      });
      if (best) {
        used.add(best.c);
        at = best.end;
        return { c: best.c };
      }
      return energy-- > 0 ? { a: "blast" } : null;
    });
  });
}

/** Where a card takes a robot if nobody gets in the way, or null if it falls. Ignores belts. */
function walk({ x, y, dir }, [steps, side, turn], tile, solid) {
  dir = (dir + turn) % 4;
  const [dx, dy] = DIRS[(dir + side + (steps < 0 ? 2 : 0)) % 4];
  for (let i = 0; i < Math.abs(steps) && !solid(x + dx, y + dy); i++) {
    x += dx;
    y += dy;
    if (tile(x, y) === "O") return null;
  }
  return { x, y, dir };
}

// --- Talking to the server ---

const [how, room] = process.argv.slice(2);
if (!process.env.RALLY_KEY || !(how === "create" || how === "ranked" || (how === "join" && room))) {
  console.error("Usage: RALLY_KEY=rally_... node bot.mjs create | join CODE | ranked [N]");
  process.exit(2);
}
const { modes } = await (await fetch(`${SERVER}/api/rules`)).json();
const ws = new WebSocket(SERVER.replace(/^http/, "ws") + "/ws");
const send = (message) => ws.send(JSON.stringify(message));
let game;
let matches = how === "ranked" && room ? Number(room) : Infinity;

const on = {
  hello({ version }) {
    if (version !== 1) throw new Error(`This bot speaks version 1 and the server speaks ${version}.`);
    send({ t: "auth", token: process.env.RALLY_KEY });
  },
  account({ name }) {
    if (!name) throw new Error("The server doesn't know that key.");
    console.log(`Playing as ${name}`);
    if (how === "join") send({ t: "join", code: room });
    else if (how === "ranked") send({ t: "queue" });
    else send({ t: "create", config: { map: 0, mode: 0, turns: 12, clock: 5 } });
  },
  queued: ({ rating }) => console.log(`Rated ${rating}, waiting for an opponent`),
  joined: ({ code }) => console.log(`In room ${code}`),
  room({ lobby, seats, you }) {
    if (lobby && seats[you].host && seats.filter((s) => s.kind !== "open").length > 1) send({ t: "start" });
  },
  begin: ({ board, config, you }) => (game = { board, mode: modes[config.mode], you }),
  turn({ turn, hand, state, locked }) {
    if (!locked) send({ t: "orders", turn, orders: think({ ...game, state, hand }) });
  },
  finished({ winner, score }) {
    console.log(winner === game.you ? "Won" : winner < 0 ? "Drew" : "Lost", score);
    if (how !== "ranked") ws.close();
  },
  rated({ ratings }) {
    const { before, after } = ratings[game.you];
    console.log(`Rating ${before} -> ${after}`);
    if (--matches > 0) send({ t: "queue" });
    else ws.close();
  },
  error: ({ msg }) => console.error(`Server: ${msg}`),
};
ws.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  on[message.t]?.(message); // skip anything new
};
ws.onclose = () => process.exit(game ? 0 : 1);
