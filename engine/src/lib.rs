//! The server's own rules and built-in bot, for browsers: matches and puzzles that need no server.
//! scripts/build-engine.sh compiles this to server/site/engine.wasm, and engine.js there loads it.
//!
//! Everything goes through `call`, with JSON both ways. See `answer`.

#[allow(dead_code)]
#[path = "../../server/src/planner.rs"]
mod planner;
mod puzzle;
#[allow(dead_code)]
#[path = "../../server/src/sim.rs"]
mod sim;

use serde_json::{Value, json};
use sim::{Card, Sim};
use std::cell::RefCell;

thread_local!(static MATCH: RefCell<Option<Sim>> = const { RefCell::new(None) });

/// Room for `n` bytes of input. `call` frees it.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    Box::leak(vec![0; n].into_boxed_slice()).as_mut_ptr()
}

/// # Safety
/// `at` and `n` come from `alloc`, or from what `call` returned, and are used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free(at: *mut u8, n: usize) {
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, n)) });
}

/// Where the answer is, in the high half, and how long it is. `free` it.
/// # Safety
/// `at` and `n` come from `alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call(at: *mut u8, n: usize) -> u64 {
    let input = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, n)) };
    let out = serde_json::from_slice(&input).map_err(|e| e.to_string()).and_then(|v| answer(&v));
    let out = out.unwrap_or_else(|e| json!({ "error": e })).to_string().into_bytes().into_boxed_slice();
    let n = out.len() as u64;
    ((Box::leak(out).as_mut_ptr() as u64) << 32) | n
}

fn hand(v: &Value) -> Option<Vec<Card>> {
    let card = |c: &Value| {
        let kind = c["type"].as_u64()? as usize;
        (kind < sim::CARDS.len()).then_some(Card { kind, pri: c["pri"].as_i64()? as i32 })
    };
    v.as_array()?.iter().map(card).collect()
}

fn answer(v: &Value) -> Result<Value, String> {
    let int = |k: &str| v[k].as_i64().ok_or(format!("{k} should be a number"));
    let ask = v["do"].as_str().unwrap_or_default();
    match ask {
        "rules" => return Ok(sim::rules()),
        "puzzle" => return puzzle::play(&v["puzzle"], &v["orders"], v["alone"] == true),
        "solve" => return puzzle::solve(&v["puzzle"], int("budget")?.max(1) as u64),
        "deal" => return Ok(sim::hand_json(&sim::deal(int("seed")? as u32))),
        "start" => {
            let (map, mode) = (int("map")?.clamp(0, 2), int("mode")?.clamp(0, 2));
            let sim = Sim::new(map as usize, mode as u8, 2, int("turns")?.clamp(1, 30) as i32);
            let out = json!({"board": sim.board(), "state": sim.state()});
            MATCH.set(Some(sim));
            return Ok(out);
        }
        _ => {}
    }
    MATCH.with_borrow_mut(|sim| {
        let sim = sim.as_mut().ok_or("no match has started")?;
        match ask {
            "plan" => {
                let hand = hand(&v["hand"]).ok_or("bad hand")?;
                Ok(json!(planner::plan(sim, (int("seat")? & 1) as usize, &hand, &v["doctrine"], int("seed")?)))
            }
            "turn" => {
                let hands = [0, 1].map(|i| hand(&v["hands"][i]));
                let [Some(a), Some(b)] = hands else { return Err("bad hands".into()) };
                let orders = [sim::read_orders(&v["orders"][0], &a), sim::read_orders(&v["orders"][1], &b)];
                let (turn, hands) = (sim.turn as u32, [a, b]);
                let events = sim.resolve(&orders, &hands);
                Ok(sim::reveal_json(turn, &orders, &hands, &events, sim))
            }
            _ => Err("no such request".into()),
        }
    })
}
