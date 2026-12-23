// The workshop: write a bot, test it, publish it. Only uses the calls in docs/API.md.
// Names, notes and errors can come from other people, so everything goes in as text, never as HTML.

import { MODES, html, load, play, root as viewer } from "/docs/board.js";
import { editor } from "/bots/editor.js";
import { test as playHere } from "/bots/local.js";

const $ = (s) => document.querySelector(s);
const saved = (key, value) => {
  try {
    if (value === undefined) return localStorage.getItem(key);
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch { /* storage is off, so nothing is remembered */ }
  return null;
};
const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

let me = JSON.parse(saved("rally.me") ?? "null"); // {name, token}
let bot = null; // GET /api/bot
let busy = false;

async function call(method, path, body) {
  let r;
  try {
    r = await fetch(path, {
      method,
      headers: { "content-type": "application/json", ...(me && { authorization: `Bearer ${me.token}` }) },
      body: body && JSON.stringify(body),
    });
  } catch {
    throw new Error("Can't reach the server. Check your connection and try again.");
  }
  const answer = await r.json().catch(() => ({ error: "The server didn't answer properly. Try again in a minute." }));
  if (r.ok) return answer;
  if (r.status === 401 && me && path !== "/api/sessions") {
    signedOut();
    throw new Error("You've been signed out. Sign in and try again.");
  }
  throw Object.assign(new Error(answer.error), { status: r.status });
}

// --- The editor ---

// Blocks and Python each have a draft of their own, so switching never loses anything.
const code = editor($("#editor"), {
  changed() {
    saved("rally.draft", code.text);
    changed("python");
  },
  run: () => test(1),
});
let blocks = null; // the block editor, once somebody wants it
let tools = null; // its module, which is big
let mode = "python";
const names = { python: "bot.py", blocks: "Your blocks" };
const source = () => (mode === "blocks" ? blocks.python : code.text);

let opened = ""; // the blocks as they were when they got their name
function named(which, name) {
  names[which] = name;
  if (which === "blocks" && blocks) opened = JSON.stringify(blocks.blocks);
  $("#file").textContent = names[mode];
}
function changed(which) {
  if (!/^Version \d+$/.test(names[which])) return;
  names[which] += ", changed";
  $("#file").textContent = names[mode];
}

async function blockEditor() {
  if (blocks) return;
  const place = $("#blocks");
  html("p", "", "Getting the blocks.", place);
  try {
    tools ??= await import("/bots/blocks.js");
  } catch {
    place.firstChild.textContent = "The blocks didn't load. Check your connection, then press Blocks again.";
    throw new Error("The blocks didn't load.");
  }
  place.replaceChildren();
  blocks = tools.blockEditor(place, {
    changed() {
      if (!blocks) return;
      const now = JSON.stringify(blocks.blocks);
      saved("rally.blocks", now);
      if (now !== opened) changed("blocks");
    },
  });
  let draft;
  try { draft = JSON.parse(saved("rally.blocks")); } catch { /* not one of ours */ }
  try { blocks.open(draft ?? tools.STARTER, { undo: false }); } catch { blocks.open(tools.STARTER, { undo: false }); }
}

async function use(which) {
  $("#editor").hidden = which === "blocks";
  $("#blocks").hidden = $("#convert").hidden = which !== "blocks";
  $("#with-blocks").setAttribute("aria-pressed", which === "blocks");
  $("#with-python").setAttribute("aria-pressed", which !== "blocks");
  try {
    if (which === "blocks") await blockEditor();
  } catch {
    $("#with-python").disabled = false;
    return;
  }
  mode = which;
  saved("rally.mode", mode);
  $("#file").textContent = names[mode];
}
$("#with-blocks").onclick = () => use("blocks");
$("#with-python").onclick = () => use("python");

/** Opens code in Python, or in blocks if that's what it was made of. */
async function open(text, name) {
  if (text.includes("\n# blocks: ")) {
    await use("blocks");
    const made = mode === "blocks" && tools.blocksIn(text);
    if (made) {
      blocks.open(made);
      return named("blocks", name);
    }
  }
  await use("python");
  code.text = text;
  code.mark();
  named("python", name);
}

const example = async () => (await fetch("/bots/example.py")).text();
$("#example").onclick = async () => {
  if (mode === "blocks") {
    blocks.open(tools.STARTER);
    named("blocks", "Your blocks");
  } else await open(await example(), "bot.py");
  $("#saved").textContent = "This is the example. Undo brings back what you had.";
};
$("#convert").onclick = async () => {
  await open(blocks.plainPython, "bot.py");
  $("#saved").textContent = "Your blocks as Python. They're still under Blocks too, but changes here don't reach them.";
};

// --- Full screen ---

const pane = $(".code");
const isFull = () => pane.classList.contains("full");
function full(on) {
  pane.classList.toggle("full", on);
  $("#full").textContent = on ? "Exit full screen" : "Full screen";
  $("#try").hidden = !on;
  // Nothing behind it should take the keyboard.
  for (const e of document.querySelectorAll(".top, .bar, .trouble, .trial, .record")) e.inert = on;
}
$("#full").onclick = () => full(!isFull());
$("#try").onclick = () => test(1);
document.addEventListener("keydown", (e) => {
  // In the editors, Escape has jobs of its own.
  if (e.key === "Escape" && isFull() && !$("#login").open && !e.target.closest("#editor, #blocks")) full(false);
});

/** Python's error without the lines of ours that called `think`. */
const tidy = (error) => error.trim()
  .replace(/^ *File "<python-input-\d+>"[^\n]*\n[^\n]*_rally_[^\n]*\n(?: *~+\n)?/gm, "")
  .replace(/"<python-input-\d+>"/g, '"bot.py"');

/** Marks the line that failed, and gives the error in short. */
function broke(error) {
  const python = error.split("\nIt printed:")[0].trim();
  const line = Number([...python.matchAll(/File "<python-input-\d+>", line (\d+)/g)].at(-1)?.[1]);
  const what = python.split("\n").at(-1);
  if (mode === "blocks") return what; // the lines aren't on show
  code.mark(line, what);
  return line ? `Line ${line}: ${what}` : what;
}

/** Runs one thing at a time, with its buttons off meanwhile. */
async function during(button, doing, where, work, { account = true } = {}) {
  if (busy) return;
  if (account && !me) return login();
  busy = true;
  const label = button.textContent;
  button.textContent = doing;
  const all = [...document.querySelectorAll("main button")].filter((b) => !b.disabled && !viewer.contains(b));
  all.forEach((b) => (b.disabled = true));
  try {
    await work();
  } catch (e) {
    where.textContent = e.message.includes("Traceback") ? broke(e.message) : e.message;
  }
  all.forEach((b) => (b.disabled = false));
  button.textContent = label;
  busy = false;
}

// --- Testing ---

const form = $("#test"), outcome = $("#outcome"), output = $("#output");

function rival() {
  const [kind, ...rest] = form.against.value.split(":");
  const value = rest.join(":");
  if (kind === "version") return { opponent: { version: Number(value) }, name: `Version ${value}` };
  if (kind === "player") return { opponent: { player: value }, name: value };
  return { opponent: {}, name: "Built-in bot" };
}

let pythonReady = false;

function show(title, text) {
  outcome.replaceChildren();
  html("strong", "", title, outcome);
  outcome.append(text);
}

const scores = (s) => s.join(" to ");

async function test(matches) {
  const button = matches > 1 ? $("#many") : isFull() ? $("#try") : form.querySelector(".go");
  if (busy) return;
  if (isFull()) $("#saved").textContent = "Playing a match.";
  await during(button, matches === 1 ? "Testing" : "Playing", outcome, async () => {
    const { opponent, name } = rival();
    const ask = { code: source(), opponent, matches };
    if (form.mode.value) ask.mode = Number(form.mode.value);
    else if (matches === 1) ask.mode = Math.floor(Math.random() * 3);
    if (form.map.value) ask.map = Number(form.map.value);
    else if (matches === 1) ask.map = Math.floor(Math.random() * 3);
    code.mark();
    output.hidden = viewer.hidden = true;
    outcome.textContent = pythonReady ? "Playing." : "Getting Python ready. The first time, that's a 9 MB download.";
    let r;
    if (opponent.player) r = await call("POST", "/api/bot/test", ask); // their code stays on the server
    else {
      if (opponent.version) ask.opponent = await call("GET", `/api/bot/versions/${opponent.version}`);
      r = await playHere(ask, (n) => { if (matches > 1) outcome.textContent = `Played ${n} of ${matches} matches.`; });
      pythonReady = true;
    }
    const failed = r.problems.length;
    if (matches === 1) {
      const title = { won: "Won", lost: "Lost", draw: "A draw", stopped: "Stopped" }[r.result];
      show(title, r.result === "stopped"
        ? "Your code failed three turns, so the match ended early."
        : `${scores(r.score)} in ${r.turns.length} turns of ${MODES[r.mode].toLowerCase()}. Your slowest turn took ${r.slowest_ms} ms.${failed ? ` It failed ${failed === 1 ? "a turn" : `${failed} turns`}.` : ""}`);
      const said = [...r.problems.map((p) => `Turn ${p.turn} failed:\n${tidy(p.error)}`), r.printed && `It printed:\n${r.printed.trimEnd()}`].filter(Boolean);
      output.textContent = said.join("\n\n");
      output.hidden = !said.length;
      viewer.hidden = false;
      const players = r.you === 0 ? ["Your code", name] : [name, "Your code"];
      if (r.turns.length) {
        load({ ...r, players });
        if (!calm) play(false);
      } else viewer.hidden = true;
    } else {
      const stopped = r.matches.at(-1).result === "stopped";
      show(`${r.wins} won, ${r.losses} lost, ${r.draws} drawn`, stopped
        ? "Your code failed three turns in one match, so it ended early."
        : `Against ${name === "Built-in bot" ? "the built-in bot" : name}, ${r.matches.length === 18 ? "" : `${r.matches.length} matches before time ran out, `}with the same cards from both sides. A few wins either way can be luck.`);
      const table = html("table", "", "", outcome);
      const row = (tag, cells) => { const tr = html("tr", "", "", table); cells.forEach((c) => html(tag, "", c, tr)); };
      row("th", ["Mode", "Won", "Lost", "Drawn"]);
      MODES.forEach((m, mode) => {
        const of = r.matches.filter((x) => x.mode === mode), count = (x) => of.filter((y) => y.result === x).length;
        if (of.length) row("td", [m, count("won"), count("lost"), count("draw")]);
      });
      output.textContent = r.problems.slice(0, 3).map((p) => `Turn ${p.turn} failed:\n${tidy(p.error)}`).join("\n\n");
      output.hidden = !failed;
    }
    if (failed) broke(r.problems[0].error);
  }, { account: form.against.value.startsWith("player:") });
  if (!isFull()) return;
  const title = outcome.querySelector("strong")?.textContent; // the result itself is behind the editor
  $("#saved").textContent = !title ? outcome.textContent
    : `${title}. ${outcome.lastChild.textContent} ${output.hidden ? "Exit full screen to watch it." : "Exit full screen for the details."}`;
}
form.onsubmit = (e) => { e.preventDefault(); test(1); };
$("#many").onclick = () => test(18);

// --- Publishing ---

function publish(goLive) {
  const f = $("#publish");
  return during(goLive ? f.querySelector(".go") : $("#save"), goLive ? "Publishing" : "Saving", $("#saved"), async () => {
    $("#saved").textContent = "Trying it on a first turn of each mode.";
    code.mark();
    const r = await call("PUT", "/api/bot", { code: source(), note: f.note.value, play: goLive || !bot });
    f.note.value = "";
    named(mode, `Version ${r.saved}`);
    $("#saved").textContent = r.version !== r.saved ? `Saved as version ${r.saved}. Version ${r.version} still plays.`
      : r.ranked ? `Published as version ${r.saved}. It plays from the next ranked match.`
        : `Published as version ${r.saved}. Press Enter ranked play to put it on the ladder.`;
    await refresh();
  });
}
$("#publish").onsubmit = (e) => { e.preventDefault(); publish(true); };
$("#save").onclick = () => publish(false);
$("#rank").onclick = () => during($("#rank"), "One moment", $("#saved"), async () => {
  const { ranked } = await call("PUT", "/api/bot", { ranked: !bot.ranked });
  $("#saved").textContent = ranked ? "It's in. It plays a match, rests a minute, and goes again." : "It has left ranked play. A match that's under way still counts.";
}).then(refresh);

$("#join").onsubmit = (e) => {
  e.preventDefault();
  const f = e.target, says = f.querySelector(".says");
  during(f.querySelector("button"), "Sending", says, async () => {
    await call("POST", "/api/bot/join", { code: f.code.value.trim().toUpperCase() });
    says.textContent = "On its way. It takes a seat in a moment.";
  });
};

// --- Your bot ---

const record = (v) => (v.wins + v.losses + v.draws ? `${v.wins} won, ${v.losses} lost, ${v.draws} drawn` : "No ranked matches");

function versions() {
  const table = $("#versions");
  table.replaceChildren();
  $("#none").hidden = !!bot;
  for (const v of [...(bot?.versions ?? [])].sort((a, b) => b.version - a.version)) {
    const live = v.version === bot.version;
    const tr = html("tr", live ? "now" : "", "", table);
    html("td", "", String(v.version), tr);
    const about = html("td", "", v.note || "No note", tr);
    html("small", "", `${new Date(v.created * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })}${live ? ", plays now" : ""}`, about);
    html("td", "", record(v), tr);
    const does = html("td", "", "", tr);
    html("button", "", "Open", does).onclick = (e) => during(e.target, "Opening", $("#saved"), async () => {
      await open((await call("GET", `/api/bot/versions/${v.version}`)).code, `Version ${v.version}`);
      $("#saved").textContent = `This is version ${v.version}. Undo brings back what you had.`;
      $(".bench").scrollIntoView({ behavior: calm ? "auto" : "smooth" });
    });
    if (!live) html("button", "", "Publish", does).onclick = (e) => during(e.target, "Publishing", $("#saved"), async () => {
      await call("PUT", "/api/bot", { version: v.version });
      $("#saved").textContent = `Version ${v.version} is published again.`;
      await refresh();
    });
  }
}

async function opponents() {
  const list = form.against, was = list.value;
  const { bots } = await call("GET", "/api/ladder").catch(() => ({ bots: [] }));
  list.replaceChildren(new Option("Built-in bot", "builtin"));
  const group = (label, options) => {
    if (!options.length) return;
    const g = document.createElement("optgroup");
    g.label = label;
    g.append(...options);
    list.append(g);
  };
  group("Your versions", (bot?.versions ?? []).map((v) => new Option(`Version ${v.version}${v.note ? `: ${v.note.slice(0, 30)}` : ""}`, `version:${v.version}`)));
  group("Ranked bots", bots.filter((b) => b.name !== me?.name).slice(0, 30).map((b) => new Option(`${b.name} (${b.rating})`, `player:${b.name}`)));
  if ([...list.options].some((o) => o.value === was)) list.value = was;
}

async function matches() {
  const list = $("#matches");
  const { matches: all } = await call("GET", `/api/matches?name=${encodeURIComponent(me.name)}`);
  list.replaceChildren();
  if (!all.length) html("li", "", bot?.ranked ? "None yet. It's waiting for an opponent." : "None yet.", list);
  for (const m of all.slice(0, 10)) {
    const li = html("li", "", "", list), seat = m.players.indexOf(me.name);
    html("button", "", `Against ${m.players[1 - seat]}`, li).onclick = async () => {
      try {
        const replay = await call("GET", `/api/matches/${m.id}`);
        output.hidden = true;
        viewer.hidden = false;
        load(replay);
        show(m.winner < 0 ? "A draw" : m.winner === seat ? "Won" : "Lost", `Ranked, against ${m.players[1 - seat]}.`);
        outcome.scrollIntoView({ behavior: calm ? "auto" : "smooth" });
      } catch (e) { li.append(` ${e.message}`); }
    };
    html("span", "", `${m.winner < 0 ? "Drew" : m.winner === seat ? "Won" : "Lost"}, ${MODES[m.mode].toLowerCase()}`, li);
  }
}

async function refresh() {
  if (me) {
    try {
      bot = await call("GET", "/api/bot");
    } catch (e) {
      if (e.status !== 404) {
        $("#standing").textContent = e.message;
        return;
      }
      bot = null;
    }
  }
  $("#title").textContent = me ? me.name : "Your bot";
  $("#account").textContent = me ? "Sign out" : "Sign in";
  $("#standing").textContent = !me ? "Write it and test it here. Sign in to publish it, and the server plays it for you."
    : !bot ? "You haven't published a bot yet."
      : `Version ${bot.version} plays. Rated ${bot.rating}, ${bot.ranked ? "in ranked play" : "not in ranked play"}.`;
  $("#rank").hidden = !bot;
  $("#rank").textContent = bot?.ranked ? "Leave ranked play" : "Enter ranked play";
  $("#rank").classList.toggle("go", !bot?.ranked);
  $("#trouble").hidden = !bot?.problem;
  $("#trouble").textContent = bot?.problem ? `In its last match: ${tidy(bot.problem)}` : "";
  $("#record").hidden = !me;
  versions();
  await Promise.all([opponents(), me && matches()]);
}

// --- Signing in ---

const dialog = $("#login"), wrong = dialog.querySelector(".wrong");
function login() {
  wrong.textContent = "";
  dialog.showModal();
}
function signedOut() {
  me = bot = null;
  saved("rally.me", null);
  refresh();
}
$("#later").onclick = () => dialog.close();
$("#account").onclick = async () => {
  if (!me) return login();
  await call("DELETE", "/api/sessions").catch(() => {});
  signedOut();
};
dialog.querySelector("form").onsubmit = async (e) => {
  e.preventDefault();
  const f = e.target, buttons = f.querySelectorAll("button");
  const path = e.submitter?.value || "/api/sessions";
  buttons.forEach((b) => (b.disabled = true));
  wrong.textContent = "";
  try {
    const { name, token } = await call("POST", path, { name: f.name.value.trim(), password: f.password.value });
    me = { name, token };
    saved("rally.me", JSON.stringify(me));
    f.reset();
    dialog.close();
    await refresh();
  } catch (err) {
    wrong.textContent = err.message;
  }
  buttons.forEach((b) => (b.disabled = false));
};

const draft = saved("rally.draft");
await refresh().catch(() => {});
const blocky = location.hash === "#blocks" || saved("rally.mode") === "blocks";
if (draft || !bot || blocky) {
  code.text = draft || (await example());
  await use(blocky ? "blocks" : "python");
} else await open(bot.code, `Version ${bot.version}`);
