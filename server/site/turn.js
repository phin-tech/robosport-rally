// One turn on a small board: the game's rules for moving, shoving, belts and falling, for two robots.

export const BOARD = [
  "..>>>.1.",
  "..O.O...",
  "........",
  ".##.....",
];
export const DIRS = [[0, -1], [1, 0], [0, 1], [-1, 0]]; // north, east, south, west
// steps, which way relative to facing, quarter turns clockwise, priority
export const CARDS = {
  "Move 3": [3, 0, 0, 880], "Move 2": [2, 0, 0, 800], "Move 1": [1, 0, 0, 670],
  "Slide right": [1, 1, 0, 545], "Slide left": [1, 3, 0, 535], "Back": [-1, 0, 0, 450],
  "Right": [0, 0, 1, 210], "Left": [0, 0, 3, 200], "U-turn": [0, 0, 2, 40],
};
export const HAND = ["Move 3", "Move 2", "Move 1", "Move 1", "Slide left", "Left", "Right"];
export const START = { you: { x: 0, y: 0, dir: 1 }, them: { x: 6, y: 3, dir: 0 } };
export const THEIRS = ["Move 2", "Move 1", "Right", "Slide left", "Move 1"];

export const tile = (x, y) => BOARD[y]?.[x] ?? "O"; // off the board is a drop too

/** Plays both programs. Calls show() after each thing that happens. Says how it ended. */
export function* turn(yours, theirs = THEIRS) {
  const robots = { you: { ...START.you, alive: true }, them: { ...START.them, alive: true } };
  const other = { you: "them", them: "you" };
  const step = (who, dir) => {
    const r = robots[who], [dx, dy] = DIRS[dir], x = r.x + dx, y = r.y + dy;
    if (tile(x, y) === "#") return false;
    const o = robots[other[who]];
    let shoved = false;
    if (o.alive && o.x === x && o.y === y) {
      if (tile(x + dx, y + dy) === "#") return false;
      o.x += dx;
      o.y += dy;
      shoved = true;
      if (tile(o.x, o.y) === "O") o.alive = false;
    }
    r.x = x;
    r.y = y;
    if (tile(x, y) === "O") r.alive = false;
    return shoved ? "shove" : "move";
  };
  for (let slot = 0; slot < 5; slot++) {
    yield { slot, robots, what: "slot" };
    const plays = [["you", yours[slot]], ["them", theirs[slot]]].filter(([, c]) => c);
    plays.sort((a, b) => CARDS[b[1]][3] - CARDS[a[1]][3]);
    for (const [who, card] of plays) {
      const r = robots[who];
      const [steps, side, turning] = CARDS[card];
      if (!r.alive) continue;
      if (turning) {
        r.dir = (r.dir + turning) % 4;
        yield { slot, robots, who, what: "turn" };
      }
      for (let i = 0; i < Math.abs(steps) && r.alive; i++) {
        const what = step(who, (r.dir + side + (steps < 0 ? 2 : 0)) % 4);
        yield { slot, robots, who, what: what || "bump" };
        if (!what) break;
      }
    }
    // Belts carry everyone together. Robots that would share a square stay put.
    const to = {};
    for (const who of ["you", "them"]) {
      const r = robots[who], belt = "^>v<".indexOf(tile(r.x, r.y));
      const [dx, dy] = r.alive && belt >= 0 ? DIRS[belt] : [0, 0];
      to[who] = tile(r.x + dx, r.y + dy) === "#" ? [r.x, r.y] : [r.x + dx, r.y + dy];
    }
    if (robots.you.alive && robots.them.alive && to.you.join() === to.them.join()) {
      for (const who of ["you", "them"]) to[who] = [robots[who].x, robots[who].y];
    }
    let carried = false;
    for (const who of ["you", "them"]) {
      const r = robots[who];
      if (r.alive && (to[who][0] !== r.x || to[who][1] !== r.y)) {
        [r.x, r.y] = to[who];
        carried = true;
        if (tile(r.x, r.y) === "O") r.alive = false;
      }
    }
    if (carried) yield { slot, robots, what: "belt" };
    if (robots.you.alive && tile(robots.you.x, robots.you.y) === "1") return yield { slot, robots, what: "won" };
  }
  yield { slot: 4, robots, what: robots.you.alive ? "missed" : "fell" };
}
