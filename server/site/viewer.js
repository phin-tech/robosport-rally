// The guide's page: a recorded match, and who is playing. /docs?match=ID shows one from the ladder.

import { MODES, get, html, load, play, root } from "/docs/board.js";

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
  root.querySelector(".caption").textContent = `${e.message} Here's another one.`;
}
if (!matchMedia("(prefers-reduced-motion: reduce)").matches) play(false);
lists().catch(() => {});
