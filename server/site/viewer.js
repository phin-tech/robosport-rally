// Plays a recorded match on the board. /docs?match=ID shows one from the ladder.

const NS = "http://www.w3.org/2000/svg";
const DIRS = [[0, -1], [1, 0], [0, 1], [-1, 0]];
const TEAM = ["#e04a3a", "#3f86e0"];
const KINDS = ["Scout", "Trooper", "Heavy"];
const MODES = ["Rally", "Salvage", "Survival"];
const LABELS = { uturn: "U-turn", left: "Left", right: "Right", back: "Back", slidel: "Slide left", slider: "Slide right", move1: "Move 1", move2: "Move 2", move3: "Move 3" };
const PAUSE = { reg: 150, play: 120, turn: 200, move: 260, bump: 150, belt: 260, gear: 200, fire: 420, die: 250, respawn: 100 };

const root = document.getElementById("viewer");
const svg = root.querySelector("svg");
const find = (s) => root.querySelector(s);
const buttons = Object.fromEntries([...root.querySelectorAll("[data-do]")].map((b) => [b.dataset.do, b]));
const el = (name, attrs = {}, parent) => {
  const e = document.createElementNS(NS, name);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  parent?.append(e);
  return e;
};
const html = (name, className, text, parent) => {
  const e = document.createElement(name);
  e.className = className;
  e.textContent = text;
  parent?.append(e);
  return e;
};
const mid = (v) => v * 40 + 20;

let match, at, robots, things, shots, running = 0, squad = 0;

function drawBoard() {
  svg.replaceChildren();
  match.board.forEach((row, y) => [...row].forEach((c, x) => {
    const wall = "#nesw".includes(c), belt = "^>v<".indexOf(c);
    const fill = c === "O" ? "#1d252b" : wall ? "#5f6fa0" : belt >= 0 ? "#39434a" : "#8f9a9c";
    el("rect", { x: x * 40 + 1, y: y * 40 + 1, width: 38, height: 38, fill }, svg);
    const g = el("g", { transform: `translate(${mid(x)} ${mid(y)})` }, svg);
    if (belt >= 0) el("path", { d: "M-9 6 L0 -5 L9 6", fill: "none", stroke: "#ffc24a", "stroke-width": 5, transform: `rotate(${belt * 90})` }, g);
    const laser = "nesw".indexOf(c);
    if (laser >= 0) el("circle", { cx: DIRS[laser][0] * 12, cy: DIRS[laser][1] * 12, r: 5, fill: "#ff6a55" }, g);
    if (c === "+") el("path", { d: "M-11 0H11M0 -11V11", stroke: "#2f7a40", "stroke-width": 7 }, g);
    if (c === "R" || c === "L") {
      el("path", { d: "M-10 0 A10 10 0 1 1 0 10", fill: "none", stroke: "#1d252b", "stroke-width": 4, transform: c === "L" ? "scale(-1 1)" : "" }, g);
      el("path", { d: "M3 4 L-6 10 L3 16Z", fill: "#1d252b", transform: c === "L" ? "scale(-1 1)" : "" }, g);
    }
    if ("123".includes(c)) {
      el("circle", { r: 16, fill: "#ffc24a" }, g);
      el("text", { y: 9, "text-anchor": "middle", "font-size": 27, "font-family": "Barlow Condensed", "font-weight": 700, fill: "#1d252b" }, g).textContent = c;
    }
  }));
  things = el("g", {}, svg);
  robots = match.start.robots.map((r) => {
    const g = el("g", { class: "robot" }, svg);
    const size = [11, 13, 16][r.kind];
    const turning = el("g", { class: "robot" }, g);
    el("rect", { x: -size, y: -size, width: size * 2, height: size * 2, rx: 4, fill: TEAM[r.seat], stroke: "#1d252b", "stroke-width": 2.5 }, turning);
    el("path", { d: `M${-size / 2} ${-size / 3} L0 ${-size - 5} L${size / 2} ${-size / 3}Z`, fill: "#f8f1de", stroke: "#1d252b", "stroke-width": 2 }, turning);
    el("title", {}, g).textContent = `${KINDS[r.kind]}, ${match.players[r.seat]}`;
    return { g, turning, angle: r.dir * 90 };
  });
  shots = el("g", { "stroke-linecap": "round" }, svg);
}

function place(id, x, y, dir) {
  const r = robots[id];
  if (x !== undefined) r.g.style.transform = `translate(${mid(x)}px, ${mid(y)}px)`;
  if (dir !== undefined) {
    r.angle += ((dir * 90 - r.angle) % 360 + 540) % 360 - 180; // the short way round
    r.turning.style.transform = `rotate(${r.angle}deg)`;
  }
}
const show = (id, alive) => { robots[id].g.style.opacity = alive ? 1 : 0; };

function settle(state) {
  shots.replaceChildren();
  things.replaceChildren();
  for (const r of state.robots) {
    place(r.id, r.x, r.y, r.dir);
    show(r.id, r.alive);
  }
  const box = (square) => ({ x: (square % 15) * 40, y: Math.floor(square / 15) * 40 });
  for (const [square] of state.crates) {
    const { x, y } = box(square);
    el("rect", { x: x + 5, y: y + 5, width: 30, height: 30, fill: "#d98a55", stroke: "#7a4524", "stroke-width": 3 }, things);
    el("path", { d: `M${x + 6} ${y + 6}l28 28`, stroke: "#7a4524", "stroke-width": 3 }, things);
  }
  for (const square of state.salvage) {
    const { x, y } = box(square);
    el("path", { d: `M${x + 20} ${y + 9}l11 11l-11 11l-11 -11Z`, fill: "#ffcf4d", stroke: "#1d252b", "stroke-width": 2 }, things);
  }
  score(state.score);
}

function score(s) {
  root.querySelectorAll(".squads b").forEach((b, i) => { b.textContent = s[i]; });
}

function apply(e) {
  if (e.t === "reg") mark(e.r);
  if (e.t === "turn") place(e.id, undefined, undefined, e.dir);
  if (e.t === "move") for (const [id, x, y] of e.m) place(id, x, y);
  if (e.t === "belt") for (const [id, x, y, dir] of e.m) place(id, x, y, dir);
  if (e.t === "gear") for (const [id, dir] of e.m) place(id, undefined, undefined, dir);
  if (e.t === "respawn") { place(e.id, e.x, e.y, e.dir); show(e.id, true); }
  if (e.t === "die") show(e.id, false);
  if (e.t === "score") {
    const now = [...root.querySelectorAll(".squads b")].map((b) => Number(b.textContent));
    now[e.seat] = e.score;
    score(now);
  }
  if (e.t === "fire") {
    for (const s of e.shots) el("line", { x1: mid(s.x0), y1: mid(s.y0), x2: mid(s.x1), y2: mid(s.y1), stroke: s.id < 0 ? "#ff6a55" : "#fff3c4", "stroke-width": s.k === "lob" ? 8 : 4 }, shots);
    for (const [id] of e.hits) robots[id].g.querySelector("rect").setAttribute("stroke", "#fff");
  }
}

function mark(register) {
  root.querySelectorAll(".tape [data-r]").forEach((s) => s.classList.toggle("now", Number(s.dataset.r) === register));
}

function program() {
  const tape = find(".tape");
  tape.replaceChildren();
  const turn = match.turns[at];
  root.querySelectorAll(".squads button").forEach((b, i) => b.setAttribute("aria-pressed", i === squad));
  KINDS.forEach((kind, robot) => {
    html("span", "who", kind, tape);
    for (let r = 0; r < 5; r++) {
      const o = turn.orders[squad][robot]?.[r];
      const card = o && o.c !== undefined ? turn.hands[squad][o.c] : null;
      const label = card ? LABELS[card.name] : o?.a ? o.a[0].toUpperCase() + o.a.slice(1) : "";
      html("span", card ? "" : o?.a ? "act" : "none", label, tape).dataset.r = r;
    }
  });
  find(".caption").textContent = `${match.players[squad]}'s program for turn ${at + 1}. Cards are cream, actions are blue.`;
  find("output").textContent = `Turn ${at + 1} of ${match.turns.length}`;
  buttons.back.disabled = at === 0;
}

const before = (turn) => (turn === 0 ? match.start : match.turns[turn - 1].state);
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

function go(turn) {
  running++;
  at = turn;
  settle(before(at));
  program();
  buttons.play.textContent = "Play turn";
  buttons.all.textContent = "Play all";
}

async function play(all) {
  const me = ++running;
  (all ? buttons.all : buttons.play).textContent = "Stop";
  for (;;) {
    settle(before(at));
    program();
    await wait(300);
    for (const e of match.turns[at].events) {
      if (me !== running) return;
      apply(e);
      if (PAUSE[e.t]) await wait(PAUSE[e.t]);
      if (e.t === "fire") {
        shots.replaceChildren();
        robots.forEach((r) => r.g.querySelector("rect").setAttribute("stroke", "#1d252b"));
      }
    }
    if (me !== running) return;
    settle(match.turns[at].state);
    mark(-1);
    if (at === match.turns.length - 1) break;
    if (!all) { at++; program(); break; }
    await wait(700);
    if (me !== running) return;
    at++;
  }
  running++;
  buttons.play.textContent = at === match.turns.length - 1 ? "Play last turn" : "Play turn";
  buttons.all.textContent = "Play all";
}

function load(m) {
  match = m;
  squad = 0;
  find(".squads").replaceChildren(...m.players.map((name, i) => {
    const b = html("button", "", name);
    b.style.setProperty("--team", TEAM[i]);
    html("b", "", "0", b);
    b.onclick = () => { squad = i; program(); };
    return b;
  }));
  drawBoard();
  go(0);
}

const get = async (path) => {
  const r = await fetch(path);
  if (!r.ok) throw new Error((await r.json()).error);
  return r.json();
};

buttons.back.onclick = () => go(at - 1);
buttons.play.onclick = () => (buttons.play.textContent === "Stop" ? go(at) : play(false));
buttons.all.onclick = () => {
  if (buttons.all.textContent === "Stop") return go(at);
  if (at === match.turns.length - 1) at = 0;
  play(true);
};

async function lists() {
  const latest = document.getElementById("latest"), best = document.getElementById("best");
  const [{ matches }, { bots }] = await Promise.all([get("/api/matches"), get("/api/ladder")]);
  if (!matches.length) html("li", "", "No ranked matches yet. Submit a bot and it could be in the first.", latest);
  for (const m of matches.slice(0, 10)) {
    const li = html("li", "", "", latest);
    html("button", "", m.players.join(" against "), li).onclick = async () => {
      history.replaceState(null, "", `?match=${m.id}`);
      try {
        load(await get(`/api/matches/${m.id}`));
        root.scrollIntoView({ block: "center" });
      } catch (e) { li.append(` ${e.message}`); }
    };
    html("span", "", m.winner < 0 ? `${MODES[m.mode]}, a draw` : `${MODES[m.mode]}, ${m.players[m.winner]} won`, li);
  }
  if (!bots.length) html("li", "", "Nobody is on the bots' ladder yet.", best);
  for (const b of bots.slice(0, 10)) {
    const li = html("li", "", b.name, best);
    html("span", "", `${b.rating}, ${b.wins} won, ${b.losses} lost`, li);
  }
}

const id = new URLSearchParams(location.search).get("match");
try {
  load(await get(/^\d+$/.test(id ?? "") ? `/api/matches/${id}` : "/docs/sample.json"));
} catch (e) {
  load(await get("/docs/sample.json"));
  find(".caption").textContent = `${e.message} Here's another one.`;
}
if (!matchMedia("(prefers-reduced-motion: reduce)").matches) play(false);
lists().catch(() => {});
