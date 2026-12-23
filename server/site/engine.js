// The server's rules, compiled for the browser from engine/. `await ready()`, then `ask({do: ...})`.

let wasm = null;
let loading = null;

/** `bytes` is for running outside a browser. */
export function ready(bytes) {
  loading ??= (async () => {
    bytes ??= await fetch("/engine.wasm").then((r) => {
      if (!r.ok) throw new Error("The rules didn't load.");
      return r.arrayBuffer();
    });
    wasm = (await WebAssembly.instantiate(bytes, {})).instance.exports;
  })().catch((e) => {
    loading = null;
    throw e;
  });
  return loading;
}

export function ask(question) {
  const input = new TextEncoder().encode(JSON.stringify(question));
  const at = wasm.alloc(input.length);
  new Uint8Array(wasm.memory.buffer, at, input.length).set(input);
  const packed = wasm.call(at, input.length);
  const [start, length] = [Number(BigInt.asUintN(32, packed >> 32n)), Number(packed & 0xffffffffn)];
  const answer = JSON.parse(new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, start, length)));
  wasm.free(start, length);
  if (answer?.error) throw new Error(answer.error);
  return answer;
}
