import { BOARD, DIRS, HAND, START, THEIRS, tile, turn } from "/turn.js";

const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
if (!calm) document.querySelector("video").play().catch(() => {});

const $ = (s) => document.querySelector(s);
const svg = $(".floor svg"), hand = $(".hand"), result = $(".result");
const el = (name, attrs, parent) => {
  const e = document.createElementNS("http://www.w3.org/2000/svg", name);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  parent.append(e);
  return e;
};
const mid = (v) => v * 40 + 20;

BOARD.forEach((row, y) => [...row].forEach((c, x) => {
  const belt = "^>v<".indexOf(c);
  el("rect", { x: x * 40 + 1, y: y * 40 + 1, width: 38, height: 38, rx: 2, fill: c === "O" ? "#1d252b" : c === "#" ? "#5f6fa0" : belt >= 0 ? "#39434a" : (x + y) % 2 ? "#97a3a4" : "#8b9799" }, svg);
  if (c === "O") el("rect", { x: x * 40 + 2.5, y: y * 40 + 2.5, width: 35, height: 35, fill: "none", stroke: "#ee6a2c", "stroke-width": 3 }, svg);
  if (belt >= 0) el("path", { d: "M-9 6 L0 -5 L9 6", fill: "none", stroke: "#ffc24a", "stroke-width": 5, transform: `translate(${mid(x)} ${mid(y)}) rotate(${belt * 90})` }, svg);
  if (c === "1") {
    el("circle", { cx: mid(x), cy: mid(y), r: 16, fill: "#ffc24a" }, svg);
    el("text", { x: mid(x), y: mid(y) + 9, "text-anchor": "middle", "font-size": 27, "font-family": "Barlow Condensed", "font-weight": 700, fill: "#1d252b" }, svg).textContent = c;
  }
}));
const path = el("path", { fill: "none", stroke: "#e04a3a", "stroke-width": 4, "stroke-dasharray": "2 8", "stroke-linecap": "round" }, svg);
const robots = {};
for (const [who, colour] of [["them", "#3f86e0"], ["you", "#e04a3a"]]) {
  const g = el("g", { class: "robot" }, svg), body = el("g", { class: "robot" }, g);
  el("rect", { x: -12, y: -12, width: 24, height: 24, rx: 4, fill: colour, stroke: "#1d252b", "stroke-width": 2.5 }, body);
  el("path", { d: "M-6 -4 L0 -17 L6 -4Z", fill: "#f8f1de", stroke: "#1d252b", "stroke-width": 2 }, body);
  robots[who] = { g, body, angle: START[who].dir * 90 };
}

let picked = []; // places in HAND, in order
let running = false, seenTheirs = false;
const cards = () => picked.map((i) => HAND[i]);

function place(who, r) {
  const v = robots[who];
  v.angle += ((r.dir * 90 - v.angle) % 360 + 540) % 360 - 180;
  v.g.style.transform = `translate(${mid(r.x)}px, ${mid(r.y)}px) scale(${r.alive === false ? 0.3 : 1})`;
  v.g.style.opacity = r.alive === false ? 0 : 1;
  v.body.style.transform = `rotate(${v.angle}deg)`;
}

function reset() {
  place("you", START.you);
  place("them", START.them);
}

/** Where your cards take you if nobody gets in the way, like the game shows. */
function preview() {
  let d = `M${mid(START.you.x)} ${mid(START.you.y)}`;
  for (const { robots: { you } } of turn(cards(), [])) {
    d += `L${mid(you.x)} ${mid(you.y)}`;
    if (!you.alive) break;
  }
  path.setAttribute("d", picked.length ? d : "");
}

function slots(root, list, press) {
  root.replaceChildren(...[0, 1, 2, 3, 4].map((i) => {
    const e = document.createElement(press && list[i] ? "button" : "span");
    e.textContent = list[i] ?? i + 1;
    e.className = list[i] ? "full" : "";
    if (press && list[i]) {
      e.setAttribute("aria-label", `Take back ${list[i]}`);
      e.disabled = running;
      e.onclick = () => press(i);
    }
    return e;
  }));
}

function draw() {
  slots($("#yours"), cards(), (i) => { picked.splice(i, 1); change(); });
  slots($("#theirs"), seenTheirs ? THEIRS : []);
  [...hand.children].forEach((b, i) => { b.disabled = running || picked.includes(i) || picked.length === 5; });
  $("#run").disabled = running || !picked.length;
  $("#clear").disabled = running || !picked.length;
}

function change() {
  reset();
  preview();
  draw();
}

for (const [i, name] of HAND.entries()) {
  const b = document.createElement("button");
  b.textContent = name;
  b.onclick = () => {
    picked.push(i);
    change();
    if (b.disabled) (hand.querySelector("button:enabled") ?? $("#run")).focus({ preventScroll: true });
  };
  hand.append(b);
}
$("#clear").onclick = () => { picked = []; result.textContent = ""; change(); };

const ENDS = {
  won: "Made it. Now do it with three robots, while three other squads are planning against you.",
  shoved: "Shoved. That plan was fine until somebody else had one. Blue will make the same moves again, so work round it.",
  fell: "Over the edge. No shoving needed. Try something shorter.",
  missed: "Out of cards, and not on the 1. Blue will make the same moves again, so you know what's coming.",
};

$("#run").onclick = async () => {
  running = true;
  result.textContent = "";
  reset();
  draw();
  path.setAttribute("d", "");
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  let end, shoved = false;
  await wait(250);
  for (const e of turn(cards())) {
    end = e.what;
    if (e.what === "shove" && e.who === "them") shoved = true;
    if (e.what === "slot") {
      seenTheirs = true;
      for (const [id, list] of [["#yours", cards()], ["#theirs", THEIRS.slice(0, e.slot + 1)]]) {
        slots($(id), list);
        $(id).children[e.slot].classList.add("now");
      }
    }
    place("you", e.robots.you);
    place("them", e.robots.them);
    await wait(e.what === "slot" ? 200 : 300);
    if (!e.robots.you.alive) { end = "fell"; break; }
  }
  running = false;
  result.textContent = ENDS[end !== "won" && shoved ? "shoved" : end] ?? ENDS.missed;
  draw();
};
change();
