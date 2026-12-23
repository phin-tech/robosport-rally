// Looks for the shortest solution away from the page, so the page doesn't freeze meanwhile.
import { ask, ready } from "/engine.js";

onmessage = async ({ data }) => {
  try {
    await ready();
    postMessage(ask({ do: "solve", puzzle: data, budget: 600_000 }));
  } catch (e) {
    postMessage({ error: e.message });
  }
};
