// Puzzles: one turn on a made-up board. The rules are the server's own, run here by engine.js, and a puzzle
// somebody made is all in its link, so none of this needs a server or an account.
// Links come from anybody: `tidy` keeps only what a puzzle has, the engine checks it, and names go in as text.

import { ask, ready } from "/engine.js";
import { act, el, html, KINDS, LABELS, stage, TEAM } from "/docs/board.js";
import { PUZZLES } from "/puzzles/set.js";

const $ = (s) => document.querySelector(s);
const says = $("#says");
const ACTIONS = { blast: "Blast", guard: "Guard", brace: "Brace", dash: "Dash", burst: "Burst", lob: "Lob" };
const ALLOWED = ["dash", "burst", "lob"]; // each kind's own, besides the first three
const CARDS = ["move1", "move2", "move3", "back", "left", "right", "uturn", "slidel", "slider"];
const W = 15, H = 11, CELLS = W * H;
const store = (key, value) => {
  try {
    if (value === undefined) return JSON.parse(localStorage.getItem(key));
    localStorage.setItem(key, JSON.stringify(value));
  } catch { /* not remembered */ }
  return null;
};

let puzzle = null;
let which = -1; // its place in PUZZLES, or -1 for somebody's own
let building = false;
let program = []; // yours: 3 robots, 5 slots of null, {c: place in hand}, or {a, x, y}
let chosen = null; // {side: "you" or "them", robot, slot}
let aiming = false; // the next square is where a lob goes
let tool = "#";
let ran = false; // blue's program is no secret after the first run
let running = false;
let cursor = null;
let svg = null;
let history = [];

const solved = store("rally.solved") ?? {};
const empty = () => [0, 1, 2].map(() => Array(5).fill(null));
const label = (s, hand) => (!s ? "" : s.a ? ACTIONS[s.a] : LABELS[hand ? hand[s.c] : s.c]);
const cost = (a) => (a === "burst" || a === "lob" ? 2 : 1);
const energy = (tape) => 4 - tape.reduce((n, s) => n + (s?.a ? cost(s.a) : 0), 0);

// --- What a puzzle is ---

const BLANK = {
  name: "", board: Array(H).fill(".".repeat(W)), crates: [], scrap: [], hand: ["move1", "move2", "left", "right"],
  you: [[5 * W + 2, 1], null, null], them: [null, null, null], goal: "checkpoints", safe: false, cards_only: false, shown: false,
};

/** Only the parts a puzzle has, whatever came in. The engine decides if they make sense. */
function tidy(p) {
  const list = (v, most) => (Array.isArray(v) ? v.slice(0, most) : []);
  const square = (v) => (Number.isInteger(v) && v >= 0 && v < CELLS ? v : 0);
  const slot = (s) => {
    if (CARDS.includes(s?.c)) return { c: s.c };
    if (s?.a === "lob") return { a: "lob", x: square(s.x), y: square(s.y) };
    return Object.hasOwn(ACTIONS, s?.a ?? "") ? { a: s.a } : null;
  };
  const robot = (r, slots) => (Array.isArray(r) ? [square(r[0]), square(r[1]) % 4, ...(slots ? [Array.from({ length: 5 }, (_, i) => slot(r[2]?.[i]))] : [])] : null);
  return {
    name: String(p.name ?? "").slice(0, 60),
    board: list(p.board, H).map((r) => String(r).slice(0, W)),
    crates: list(p.crates, CELLS).map(square),
    scrap: list(p.scrap, CELLS).map(square),
    hand: list(p.hand, 10).filter((c) => CARDS.includes(c)),
    you: [0, 1, 2].map((i) => robot(p.you?.[i])),
    them: [0, 1, 2].map((i) => robot(p.them?.[i], true)),
    goal: ["checkpoints", "scrap", "destroy"].includes(p.goal) ? p.goal : "checkpoints",
    safe: p.safe === true, cards_only: p.cards_only === true, shown: p.shown === true,
    ...(Number.isInteger(p.par) && p.par > 0 && p.par <= 15 && { par: p.par }),
  };
}

async function through(bytes, stream, most = 65536) {
  const reader = new Blob([bytes]).stream().pipeThrough(stream).getReader();
  const parts = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > most) throw new Error("too big");
    parts.push(value);
  }
  return new Uint8Array(await new Blob(parts).arrayBuffer());
}
async function pack(p) {
  const small = await through(new TextEncoder().encode(JSON.stringify(p)), new CompressionStream("deflate-raw"));
  return btoa(String.fromCharCode(...small)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}
async function unpack(text) {
  const bytes = Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
  return tidy(JSON.parse(new TextDecoder().decode(await through(bytes, new DecompressionStream("deflate-raw")))));
}

const play = (orders, alone = false) => ask({ do: "puzzle", puzzle, orders, alone });

function aim(p) {
  const count = new Set(p.board.join("").replace(/[^123]/g, "")).size;
  const what = p.goal === "scrap" ? (p.scrap.length === 1 ? "Collect the scrap" : `Collect all ${p.scrap.length} pieces of scrap`)
    : p.goal === "destroy" ? (p.them.filter(Boolean).length === 1 ? "Destroy the blue robot" : "Destroy every blue robot")
      : count === 0 ? "Put a 1 on the board for red to reach" : count === 1 ? "Get a red robot to the 1" : count === 2 ? "Touch the 1, then the 2" : "Touch the 1, the 2 and the 3, in order";
  return `${what}${p.safe ? " without losing a robot" : ""}.${p.cards_only ? " Cards only." : ""}`;
}

// --- The board ---

/** Draws it from the puzzle itself, so that half-built ones that can't be played show too. */
function draw() {
  const robots = [...puzzle.you, ...puzzle.them].map((r, id) => ({
    id, seat: id < 3 ? 0 : 1, kind: id % 3, x: (r?.[0] ?? 0) % W, y: Math.floor((r?.[0] ?? 0) / W), dir: r?.[1] ?? 0, hp: 9, alive: !!r,
  }));
  svg = stage({
    board: building || puzzle.goal === "checkpoints" ? puzzle.board : puzzle.board.map((r) => r.replace(/[123]/g, ".")),
    players: ["You", "Blue"],
    start: { robots, crates: puzzle.crates.map((c) => [c, 2]), salvage: building || puzzle.goal === "scrap" ? puzzle.scrap : [], score: [0, 0] },
  });
  let [x0, y0, x1, y1] = [0, 0, W, H];
  if (!building) { // close in on what isn't a hole
    const used = [...puzzle.board.join("")].flatMap((c, i) => (c === "O" ? [] : [[i % W, Math.floor(i / W)]]));
    const xs = used.map((u) => u[0]), ys = used.map((u) => u[1]);
    [x0, y0, x1, y1] = [Math.max(0, Math.min(...xs) - 1), Math.max(0, Math.min(...ys) - 1), Math.min(W, Math.max(...xs) + 2), Math.min(H, Math.max(...ys) + 2)];
  }
  svg.setAttribute("viewBox", `${x0 * 40} ${y0 * 40} ${(x1 - x0) * 40} ${(y1 - y0) * 40}`);
  svg.setAttribute("aria-label", building ? "The board. Arrow keys move, Enter places the chosen piece." : "The board");
  if (!building) paths();
  if (cursor !== null) point(cursor);
}

/** Where your program goes if blue stands still, as in the game. */
function paths() {
  svg.querySelectorAll(".path").forEach((p) => p.remove());
  let r;
  try { r = play(program, true); } catch { return; }
  const spots = r.start.robots.map((b) => [[b.x, b.y]]);
  for (const e of r.turns[0].events) if (e.t === "move" || e.t === "belt") for (const [id, x, y] of e.m) spots[id].push([x, y]);
  puzzle.you.forEach((_, id) => {
    if (spots[id].length > 1) el("path", { class: "path", stroke: TEAM[0], d: `M${spots[id].map(([x, y]) => `${x * 40 + 20} ${y * 40 + 20}`).join("L")}` }, svg);
  });
  for (const s of program[2]) if (s?.a === "lob") el("circle", { class: "path", stroke: TEAM[0], cx: s.x * 40 + 20, cy: s.y * 40 + 20, r: 14 }, svg);
}

function point(square) {
  cursor = square;
  svg.querySelector(".cursor")?.remove();
  el("rect", { class: "cursor", x: (square % W) * 40 + 2, y: Math.floor(square / W) * 40 + 2, width: 36, height: 36 }, svg);
}

function squareAt(e) {
  const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(svg.getScreenCTM().inverse());
  const x = Math.floor(p.x / 40), y = Math.floor(p.y / 40);
  return x >= 0 && x < W && y >= 0 && y < H ? y * W + x : null;
}

const boardSvg = $("#viewer svg");
let painting = null;
boardSvg.addEventListener("pointerdown", (e) => {
  const square = squareAt(e);
  if (square === null || running) return;
  if (aiming) return target(square);
  if (!building) return;
  remember();
  painting = square;
  boardSvg.setPointerCapture(e.pointerId);
  place(square, true);
});
boardSvg.addEventListener("pointermove", (e) => {
  const square = painting === null ? null : squareAt(e);
  if (square === null || square === painting) return;
  painting = square;
  place(square, false);
});
for (const end of ["pointerup", "pointercancel"]) boardSvg.addEventListener(end, () => (painting = null));
boardSvg.addEventListener("keydown", (e) => {
  if (!building && !aiming) return;
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -W, ArrowDown: W }[e.key];
  if (step) {
    e.preventDefault();
    const from = cursor ?? 5 * W + 7, to = from + step;
    if (to >= 0 && to < CELLS && (Math.abs(step) === W || Math.floor(to / W) === Math.floor(from / W))) point(to);
    $(".where").textContent = `${cursor % W + 1} across, ${Math.floor(cursor / W) + 1} down`;
  } else if ((e.key === "Enter" || e.key === " ") && cursor !== null) {
    e.preventDefault();
    if (aiming) return target(cursor);
    remember();
    place(cursor, true);
  }
});

// --- Programs ---

const tapes = (side) => (side === "you" ? program : puzzle.them.map((r) => r?.[2] ?? null));

function choose(side, robot, slot) {
  chosen = { side, robot, slot };
  aiming = false;
}
/** The next free slot after this one, or else the one it was. */
function advance() {
  const tape = tapes(chosen.side)[chosen.robot];
  const free = [...tape.keys()].map((i) => (i + chosen.slot) % 5).find((i) => !tape[i]);
  if (free !== undefined) chosen.slot = free;
}

function put(slot) {
  tapes(chosen.side)[chosen.robot][chosen.slot] = slot;
  if (slot?.a !== "lob") advance();
  changed();
}

function target(square) {
  aiming = false;
  put({ a: "lob", x: square % W, y: Math.floor(square / W) });
  advance();
  show();
}

function rows(root, side, open) {
  root.replaceChildren();
  const robots = puzzle[side];
  if (!robots.some(Boolean)) return;
  html("h2", "", side === "you" ? "Your program" : "Blue's program", root);
  if (side === "them" && !open) {
    html("p", "hint", "You'll see it when it runs.", root);
    return;
  }
  robots.forEach((r, robot) => {
    if (!r) return;
    const tape = tapes(side)[robot];
    const row = html("div", "row", "", root);
    const who = html("b", "", KINDS[robot], row);
    if (open === "edit" && !puzzle.cards_only) html("small", "", `energy ${energy(tape)}`, who);
    tape.forEach((s, slot) => {
      const e = html(open === "edit" ? "button" : "span", s?.a ? "act" : s ? "card" : "", label(s, side === "you" && puzzle.hand) || String(slot + 1), row);
      e.dataset.slot = slot;
      if (open !== "edit") return;
      const now = chosen?.side === side && chosen.robot === robot && chosen.slot === slot;
      e.classList.toggle("now", now);
      e.setAttribute("aria-label", `${KINDS[robot]}, slot ${slot + 1}: ${label(s, side === "you" && puzzle.hand) || "empty"}`);
      e.setAttribute("aria-pressed", now);
      e.disabled = running;
      e.onclick = () => {
        if (building) remember();
        choose(side, robot, slot);
        if (s) {
          tape[slot] = null;
          changed();
        } else show();
        root.querySelectorAll(".row button").forEach((b) => b.classList.contains("now") && b.focus());
      };
    });
  });
}

function choices(root) {
  root.replaceChildren();
  const button = (text, className, off, click, parent) => {
    const b = html("button", className, text, parent);
    b.disabled = running || off;
    b.onclick = click;
  };
  if (building) {
    html("h2", "", `Your cards, ${puzzle.hand.length} of 10`, root);
    const hand = html("div", "choices", "", root);
    puzzle.hand.forEach((c, i) => button(LABELS[c], "", false, () => { remember(); puzzle.hand.splice(i, 1); changed(); }, hand));
    if (!puzzle.hand.length) html("p", "hint", "None yet. Add some below.", hand);
    html("p", "hint", chosen ? `Press a card above to remove it. Add one to your cards, or to the blue ${KINDS[chosen.robot]}'s slot ${chosen.slot + 1}:` : "Press a card to remove it. Add one:", root);
  } else html("h2", "", "Your cards", root);
  const cards = html("div", "choices", "", root);
  if (building) {
    for (const c of CARDS) {
      button(LABELS[c], "", !chosen && puzzle.hand.length >= 10, () => {
        remember();
        if (chosen) return put({ c });
        puzzle.hand.push(c);
        changed();
      }, cards);
    }
  } else {
    const used = new Set(program.flat().filter((s) => s && !s.a).map((s) => s.c));
    puzzle.hand.forEach((c, i) => button(LABELS[c], "", used.has(i) || !chosen, () => put({ c: i }), cards));
  }
  if (chosen && !(puzzle.cards_only && chosen.side === "you")) {
    const acts = html("div", "choices", "", root);
    const tape = tapes(chosen.side)[chosen.robot], left = energy(tape) + (tape[chosen.slot]?.a ? cost(tape[chosen.slot].a) : 0);
    for (const a of ["blast", "guard", "brace", ALLOWED[chosen.robot]]) {
      button(ACTIONS[a], "act", left < cost(a), () => {
        if (building) remember();
        if (a !== "lob") return put({ a });
        aiming = true;
        says.textContent = "Press the square to lob at. It reaches 6 steps.";
        show();
        svg.focus({ preventScroll: true });
      }, acts);
    }
  }
  if (building && chosen) button("Done with blue", "piece", false, () => { chosen = null; show(); }, html("div", "choices", "", root));
}

// --- Building ---

const PIECES = [
  [["Floor", "."], ["Wall", "#"], ["Drop", "O"], ["Crate", "crate"], ["Repair", "+"]],
  [["1", "1"], ["2", "2"], ["3", "3"], ["Scrap", "scrap"]],
  [["Belt", "belt"], ["Gear", "gear"], ["Laser", "laser"]],
  [["Red Scout", "you0"], ["Red Trooper", "you1"], ["Red Heavy", "you2"]],
  [["Blue Scout", "them0"], ["Blue Trooper", "them1"], ["Blue Heavy", "them2"]],
];
const TURNING = { belt: "^>v<", gear: "RL", laser: "nesw" };

function pieces() {
  const root = $("#tools");
  root.replaceChildren();
  html("h2", "", "Pieces", root);
  for (const group of PIECES) {
    const row = html("div", "choices", "", root);
    for (const [name, t] of group) {
      const b = html("button", "piece", name, row);
      b.setAttribute("aria-pressed", t === tool);
      b.onclick = () => { tool = t; pieces(); };
    }
  }
  html("p", "hint", "Press or drag on the board. Press a robot, belt, gear or laser again to turn it. Floor clears a square.", root);
}

const without = (list, square) => list.filter((c) => c !== square);
function setTile(square, c) {
  const y = Math.floor(square / W), row = puzzle.board[y];
  puzzle.board[y] = row.slice(0, square % W) + c + row.slice((square % W) + 1);
}

function place(square, pressed) {
  const old = puzzle.board[Math.floor(square / W)][square % W];
  const robot = /^(you|them)(\d)$/.exec(tool);
  if (robot) {
    const [, side, kind] = robot, was = puzzle[side][kind];
    if (was?.[0] === square) {
      if (pressed) was[1] = (was[1] + 1) % 4;
    } else {
      sweep(square);
      puzzle[side][kind] = [square, was?.[1] ?? (side === "you" ? 1 : 3), ...(side === "them" ? [was?.[2] ?? Array(5).fill(null)] : [])];
    }
    if ("#neswO".includes(old)) setTile(square, ".");
    if (side === "them") choose("them", Number(kind), 0);
  } else if (tool === "crate" || tool === "scrap") {
    const list = tool === "crate" ? "crates" : "scrap", had = puzzle[list].includes(square);
    if (had && !pressed) return;
    sweep(square);
    if ("#neswO".includes(old) || tool === "crate") setTile(square, ".");
    if (!had) puzzle[list].push(square);
  } else {
    const turns = TURNING[tool];
    const at = turns ? turns.indexOf(old) : -1;
    if (at >= 0 && !pressed) return;
    const c = turns ? turns[(at + 1) % turns.length] : tool;
    if ("#neswO".includes(c) || tool === ".") sweep(square);
    puzzle.crates = without(puzzle.crates, square);
    setTile(square, c);
  }
  changed();
}
/** Takes whatever stands on a square off it. */
function sweep(square) {
  puzzle.crates = without(puzzle.crates, square);
  puzzle.scrap = without(puzzle.scrap, square);
  for (const side of ["you", "them"]) puzzle[side] = puzzle[side].map((r) => (r?.[0] === square ? null : r));
}

function remember() {
  history.push(JSON.stringify(puzzle));
  if (history.length > 200) history.shift();
}

function settings() {
  $("#title").value = puzzle.name;
  $("#aim").value = puzzle.goal;
  $("#safe").checked = puzzle.safe;
  $("#cards-only").checked = puzzle.cards_only;
  $("#shown").checked = puzzle.shown;
}
$("#title").oninput = (e) => { puzzle.name = e.target.value; store("rally.puzzle", puzzle); $("#name").textContent = puzzle.name || "Untitled puzzle"; };
$("#aim").onchange = (e) => { remember(); puzzle.goal = e.target.value; changed(); };
for (const [id, key] of [["#safe", "safe"], ["#cards-only", "cards_only"], ["#shown", "shown"]]) $(id).onchange = (e) => { remember(); puzzle[key] = e.target.checked; changed(); };
$("#undo").onclick = () => {
  if (!history.length) return;
  puzzle = JSON.parse(history.pop());
  chosen = null;
  settings();
  changed();
};

/** Something about the puzzle or the program is different now. */
function changed() {
  if (building) {
    delete puzzle.par; // it was for the puzzle as it was before
    if (chosen && !puzzle.them[chosen.robot]) chosen = null;
    store("rally.puzzle", puzzle);
  }
  if (!aiming) says.textContent = "";
  show();
}

let solver = null;
function solve(p) {
  solver?.terminate();
  return new Promise((done, fail) => {
    solver = new Worker("/puzzles/solver.js", { type: "module" });
    solver.onmessage = ({ data }) => (data.error ? fail(new Error(data.error)) : done(data));
    solver.onerror = () => fail(new Error("The checker didn't load. Try again."));
    solver.postMessage(p);
  });
}
$("#check").onclick = async () => {
  const p = JSON.stringify(puzzle);
  says.textContent = "Trying every program.";
  try {
    const r = await solve(puzzle);
    if (JSON.stringify(puzzle) !== p) return; // it's a different puzzle by now
    if (r.slots === 0) says.textContent = "It solves itself: doing nothing works. Make it harder.";
    else if (r.slots) {
      puzzle.par = r.slots;
      store("rally.puzzle", puzzle);
      says.textContent = `It can be solved ${r.all ? "in" : "in at most"} ${r.slots} ${r.slots === 1 ? "slot" : "slots"}. Copy the link to share it.`;
    } else says.textContent = r.all ? "There's no solution. Move something, or add a card." : "Too many programs to try them all, and none so far works. Press Try it and solve it yourself, and you can share it.";
  } catch (e) {
    says.textContent = e.message;
  }
  show();
};

$("#share").onclick = async () => {
  const link = `${location.origin}/puzzles#p=${await pack(puzzle)}`;
  try {
    await navigator.clipboard.writeText(link);
    says.textContent = "Copied. The whole puzzle is in the link, so anybody you send it to can play.";
  } catch {
    says.textContent = `Copy this link: ${link}`;
  }
};

// --- Playing ---

function show() {
  document.body.classList.toggle("building", building);
  document.body.classList.toggle("aiming", aiming);
  $("#name").textContent = puzzle.name || "Untitled puzzle";
  $("#goal").textContent = aim(puzzle);
  $("#settings").hidden = $("#tools").hidden = !building;
  $("#yours").hidden = building;
  const own = which < 0 && !building;
  for (const [id, on] of [["run", !building], ["clear", !building], ["check", building], ["try", building], ["undo", building], ["share", (building || own) && puzzle.par], ["edit", !building]]) $(`#${id}`).hidden = !on;
  $("#undo").disabled = !history.length;
  $("#run").disabled = running || !program.flat().some(Boolean);
  $("#clear").disabled = running || !program.flat().some(Boolean);
  $("#edit").textContent = own && store("rally.puzzle")?.name === puzzle.name ? "Back to building" : "Change this puzzle";
  $("#edit").disabled = running;
  rows($("#yours"), "you", "edit");
  rows($("#theirs"), "them", building ? "edit" : puzzle.shown || ran ? "read" : null);
  choices($("#hand"));
  if (!running) draw();
  $("#list").replaceChildren(...PUZZLES.map((p, i) => {
    const li = html("li", solved[p.name] ? "done" : "", ""), b = html("button", "", String(i + 1), li);
    b.setAttribute("aria-label", `Puzzle ${i + 1}, ${p.name}${solved[p.name] ? ", solved" : ""}`);
    if (i === which) b.setAttribute("aria-current", "true");
    b.onclick = () => (location.hash = i + 1);
    return li;
  }));
}

function begin(p, i = -1) {
  puzzle = p;
  which = i;
  building = false;
  program = empty();
  ran = aiming = false;
  cursor = null;
  const robot = p.you.findIndex(Boolean);
  chosen = robot < 0 ? null : { side: "you", robot, slot: 0 };
  $("#next").hidden = true;
  says.textContent = i === 0 ? "Press a card to put it in the marked slot. The dots show where you'd go. Press a filled slot to empty it." : "";
  show();
}

function build(p) {
  puzzle = p;
  which = -1;
  building = true;
  chosen = null;
  history = [];
  $("#next").hidden = true;
  says.textContent = "";
  settings();
  pieces();
  show();
}

function verdict(r) {
  const used = program.flat().filter(Boolean).length;
  if (r.solved) {
    const best = puzzle.par;
    return `Solved in ${used} ${used === 1 ? "slot" : "slots"}. ${!best || (which < 0 && used <= best) ? "" : used <= best ? "Nobody can do it in fewer." : `It can be done in ${best}.`}`.trim();
  }
  const lost = r.lost === 0 ? "" : r.lost === 1 ? " You lost a robot." : ` You lost ${r.lost} robots.`;
  if (r.done === r.of) return `So close.${lost} ${puzzle.safe ? "Bring everybody through." : "Somebody has to be left."}`;
  const part = r.of === 1 ? "Not this time." : `${r.done} of ${r.of}.`;
  return `${part}${lost} Blue does the same every time, so work round it.`.replace(puzzle.them.some(Boolean) ? "" : / Blue does.*$/, "");
}

$("#run").onclick = async () => {
  const r = play(program);
  const mine = puzzle;
  running = true;
  ran = true;
  says.textContent = "";
  draw();
  svg.querySelectorAll(".path").forEach((p) => p.remove());
  show();
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let register = [];
  const all = async () => { // by register, to mark the slots as they play
    for (const e of [...r.turns[0].events, { t: "reg" }]) {
      if (e.t === "reg" && register.length) {
        const slot = register[0].r;
        document.querySelectorAll(".row [data-slot]").forEach((s) => s.classList.toggle("plays", Number(s.dataset.slot) === slot));
        if (!(await act(register)) || puzzle !== mine) return false;
        register = [];
      }
      register.push(e);
    }
    return true;
  };
  const finished = calm ? true : await all();
  running = false;
  if (!finished || puzzle !== mine) return show();
  // The board stays as it ended until something changes.
  const { turns, board } = r;
  const text = verdict(r);
  show();
  svg = stage({ board, players: ["You", "Blue"], start: turns[0].state });
  says.textContent = text;
  if (r.solved) {
    const used = program.flat().filter(Boolean).length;
    if (which >= 0) {
      solved[puzzle.name] = Math.min(used, solved[puzzle.name] ?? 99);
      store("rally.solved", solved);
      $("#list").children[which].className = "done";
      $("#next").hidden = which === PUZZLES.length - 1;
    } else if (!puzzle.par) {
      puzzle.par = used;
      if (store("rally.puzzle")?.name === puzzle.name) store("rally.puzzle", puzzle);
      $("#share").hidden = false;
      says.textContent = `${text} You can share it now.`;
    }
  }
};
$("#clear").onclick = () => { program = empty(); choose("you", puzzle.you.findIndex(Boolean), 0); changed(); };
$("#next").onclick = () => (location.hash = which + 2);
$("#try").onclick = () => {
  try {
    play(null);
    begin(structuredClone(puzzle));
  } catch (e) { says.textContent = e.message; }
};
$("#edit").onclick = () => {
  const p = structuredClone(puzzle);
  if (which >= 0) p.name = "";
  store("rally.puzzle", p);
  if (location.hash === "#build") build(p);
  else location.hash = "build";
};
$("#build").onclick = () => (location.hash === "#build" ? build(tidy(store("rally.puzzle") ?? BLANK)) : (location.hash = "build"));

async function open() {
  const where = location.hash.slice(1);
  if (where === "build") return build(tidy(store("rally.puzzle") ?? structuredClone(BLANK)));
  if (where.startsWith("p=")) {
    try {
      const p = await unpack(where.slice(2, 12_000));
      puzzle = p;
      play(null);
      return begin(p);
    } catch {
      begin(PUZZLES[0], 0);
      says.textContent = "That link doesn't hold a puzzle that works. Part of it may be missing. Here's one of ours.";
      return;
    }
  }
  const first = PUZZLES.findIndex((p) => !solved[p.name]);
  const i = /^\d+$/.test(where) ? Number(where) - 1 : Math.max(0, first);
  begin(PUZZLES[Math.min(Math.max(i, 0), PUZZLES.length - 1)], Math.min(Math.max(i, 0), PUZZLES.length - 1));
}

try {
  await ready();
  addEventListener("hashchange", open);
  await open();
} catch {
  $("#name").textContent = "Puzzles";
  says.textContent = "The puzzles didn't load. Check your connection and reload the page.";
}
