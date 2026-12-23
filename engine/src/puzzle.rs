//! A puzzle is one turn with everything set up beforehand: a board, up to three robots a side, the cards you may
//! use, and what blue will do. They arrive in links, so nothing in them is taken on trust.

use crate::sim::*;
use indexmap::IndexSet;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SQUARES: &[u8] = b".#neswO^>v<RL+123";

/// {board, crates, scrap, you: [[square, dir] or null, ...], them: [[square, dir, slots] or null, ...],
///  hand: [names], goal: "checkpoints", "scrap" or "destroy", safe}
/// `cards_only` is a puzzle without actions.
struct Puzzle {
    sim: Sim,
    hands: [Vec<Card>; 2],
    /// What blue will do.
    theirs: Orders,
    goal: String,
    checkpoints: i32,
    scrap: i32,
    /// Which robots there are, red ones first.
    placed: [bool; SQUAD * 2],
    safe: bool,
    cards_only: bool,
}

fn read(p: &Value) -> Result<Puzzle, String> {
    let (mode, goal) = match p["goal"].as_str() {
        Some("checkpoints") => (RALLY, "checkpoints"),
        Some("scrap") => (SALVAGE, "scrap"),
        Some("destroy") => (SURVIVAL, "destroy"),
        _ => return Err("Choose a goal.".into()),
    };
    let rows: Vec<&str> = p["board"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut tiles = rows.concat().into_bytes();
    if rows.len() != H as usize
        || rows.iter().any(|r| r.len() != W as usize)
        || tiles.iter().any(|t| !SQUARES.contains(t))
    {
        return Err("That board isn't right.".into());
    }
    let checkpoints = (b'1'..=b'3').filter(|n| tiles.contains(n)).count() as i32;
    if mode == RALLY {
        if checkpoints == 0 {
            return Err("Put a checkpoint on the board.".into());
        }
        if (b'1'..=b'3').take(checkpoints as usize).any(|n| !tiles.contains(&n)) {
            return Err("Checkpoints have to start at 1, without gaps.".into());
        }
    } else {
        tiles.iter_mut().filter(|t| (b'1'..=b'3').contains(t)).for_each(|t| *t = b'.');
    }

    let mut taken = IndexSet::new();
    let mut square = |v: &Value| {
        let c = v.as_u64().map(|c| c as usize).filter(|c| *c < tiles.len()).ok_or("Something is off the board.")?;
        if tiles[c] == b'O' || b"#nesw".contains(&tiles[c]) || !taken.insert(c) {
            return Err("Something is standing where it can't.".to_string());
        }
        Ok(c)
    };
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut robots = [None; SQUAD * 2];
    for (i, r) in robots.iter_mut().enumerate() {
        let from = &p[if i < SQUAD { "you" } else { "them" }][i % SQUAD];
        if !from.is_null() {
            let dir = from[1].as_u64().filter(|d| *d < 4).ok_or("A robot faces nowhere.")?;
            *r = Some((square(&from[0])?, dir as usize));
        }
    }
    let crates: BTreeMap<usize, i32> =
        list(&p["crates"]).iter().map(|c| Ok((square(c)?, 2))).collect::<Result<_, String>>()?;
    let mut scrap: IndexSet<usize> = list(&p["scrap"]).iter().map(&mut square).collect::<Result<_, String>>()?;
    if robots[..SQUAD].iter().all(Option::is_none) {
        return Err("Put at least one red robot on the board.".into());
    }
    if mode == SURVIVAL && robots[SQUAD..].iter().all(Option::is_none) {
        return Err("Put a blue robot on the board to destroy.".into());
    }
    if mode == SALVAGE && scrap.is_empty() {
        return Err("Put some scrap on the board.".into());
    }
    if mode != SALVAGE {
        scrap.clear();
    }
    let wanted = scrap.len() as i32;

    let card = |name: &Value, first: i32| {
        let kind = CARDS.iter().position(|c| Some(c.name) == name.as_str()).ok_or("There's no such card.")?;
        Ok::<_, String>(Card { kind, pri: CARDS[kind].lowest(first) })
    };
    let names = list(&p["hand"]);
    if names.len() > HAND {
        return Err("That's too many cards.".into());
    }
    // Between equal cards, yours goes first.
    let mine = names.iter().map(|n| card(n, 1)).collect::<Result<Vec<_>, _>>()?;
    let mut theirs = vec![];
    let mut program = vec![];
    for r in 0..SQUAD {
        let mut tape = vec![];
        for slot in list(&p["them"][r][2]).iter().take(REGISTERS) {
            if slot["c"].is_string() {
                tape.push(json!({"c": theirs.len()}));
                theirs.push(card(&slot["c"], 0)?);
            } else {
                tape.push(slot.clone());
            }
        }
        program.push(tape);
    }
    let theirs_do = read_orders(&json!(program), &theirs);
    Ok(Puzzle {
        sim: Sim::puzzle(mode, tiles, crates, scrap, &robots),
        hands: [mine, theirs],
        theirs: theirs_do,
        goal: goal.into(),
        checkpoints,
        scrap: wanted,
        placed: robots.map(|r| r.is_some()),
        safe: p["safe"] == true,
        cards_only: p["cards_only"] == true,
    })
}

struct Verdict {
    done: i32,
    of: i32,
    lost: usize,
    solved: bool,
}

impl Puzzle {
    fn judge(&self, sim: &Sim) -> Verdict {
        let count = |robots: std::ops::Range<usize>, alive: bool| {
            robots.filter(|i| self.placed[*i] && sim.robots[*i].alive == alive).count()
        };
        let lost = count(0..SQUAD, false);
        let (done, of) = match sim.mode {
            RALLY => (sim.score[0].min(self.checkpoints), self.checkpoints),
            SALVAGE => (sim.score[0], self.scrap),
            _ => {
                let gone = count(SQUAD..SQUAD * 2, false);
                (gone as i32, (gone + count(SQUAD..SQUAD * 2, true)) as i32)
            }
        };
        let solved = done == of && count(0..SQUAD, true) > 0 && (!self.safe || lost == 0);
        Verdict { done, of, lost, solved }
    }
}

/// `alone` leaves blue standing still, to show where a program goes if nobody interferes.
pub fn play(p: &Value, orders: &Value, alone: bool) -> Result<Value, String> {
    let p = read(p)?;
    let mut mine = read_orders(orders, &p.hands[0]);
    if p.cards_only {
        mine.iter_mut().flatten().filter(|s| matches!(s, Some(Slot::Do(_)))).for_each(|s| *s = None);
    }
    let orders = [mine, if alone { Orders::default() } else { p.theirs }];
    let mut sim = p.sim.clone();
    let events = sim.resolve(&orders, &p.hands);
    let v = p.judge(&sim);
    Ok(
        json!({"board": p.sim.board(), "start": p.sim.state(), "turns": [reveal_json(1, &orders, &p.hands, &events, &sim)],
        "goal": p.goal, "done": v.done, "of": v.of, "lost": v.lost, "solved": v.solved}),
    )
}

/// Tries every program, up to `budget` steps. Gives the one that uses the fewest slots, and whether it saw them all.
pub fn solve(p: &Value, budget: u64) -> Result<Value, String> {
    let p = read(p)?;
    let mut s = Search { orders: [Orders::default(), p.theirs], best: None, ways: 0, left: budget, p: &p };
    s.register(0, &p.sim, 0, [ENERGY; SQUAD], 0);
    let all = s.left > 0;
    Ok(json!({"all": all, "ways": s.ways, "slots": s.best.as_ref().map(|b| b.0), "orders": s.best.map(|b| b.1)}))
}

struct Search<'a> {
    p: &'a Puzzle,
    orders: [Orders; 2],
    best: Option<(u32, Orders)>,
    ways: u64,
    left: u64,
}

impl Search<'_> {
    /// `used` has a bit for each card already in the program.
    fn register(&mut self, reg: usize, sim: &Sim, used: u32, energy: [i32; SQUAD], slots: u32) {
        if reg == REGISTERS || sim.over {
            if self.p.judge(sim).solved {
                self.ways += 1;
                if self.best.as_ref().is_none_or(|b| slots < b.0) {
                    self.best = Some((slots, self.orders[0]));
                }
            }
            return;
        }
        self.robot(0, reg, sim, used, energy, slots);
    }

    /// Fills this register for one robot after another, then plays it.
    fn robot(&mut self, kind: usize, reg: usize, sim: &Sim, used: u32, energy: [i32; SQUAD], slots: u32) {
        if self.left == 0 {
            return;
        }
        if kind == SQUAD {
            self.left -= 1;
            let mut next = sim.clone();
            next.quiet_register(reg, &self.orders, &self.p.hands);
            return self.register(reg + 1, &next, used, energy, slots);
        }
        self.robot(kind + 1, reg, sim, used, energy, slots);
        if !self.p.placed[kind] || !sim.robots[kind].alive {
            return;
        }
        let hand = &self.p.hands[0];
        for (i, card) in hand.iter().enumerate() {
            // Equal cards do the same, so only the first that's left is worth a try.
            let earlier = hand[..i].iter().enumerate().any(|(j, c)| c.kind == card.kind && used >> j & 1 == 0);
            if used >> i & 1 == 0 && !earlier {
                self.orders[0][kind][reg] = Some(Slot::Card(i));
                self.robot(kind + 1, reg, sim, used | 1 << i, energy, slots + 1);
            }
        }
        for action in self.actions(kind, sim) {
            if energy[kind] >= action.cost() {
                let mut energy = energy;
                energy[kind] -= action.cost();
                self.orders[0][kind][reg] = Some(Slot::Do(action));
                self.robot(kind + 1, reg, sim, used, energy, slots + 1);
            }
        }
        self.orders[0][kind][reg] = None;
    }

    fn actions(&self, kind: usize, sim: &Sim) -> Vec<Action> {
        if self.p.cards_only {
            return vec![];
        }
        let mut all = vec![Action::Blast, Action::Guard, Action::Brace];
        match kind {
            0 => all.push(Action::Dash),
            1 => all.push(Action::Burst),
            // Only shells that could hit somebody.
            _ => {
                let at = |r: &Robot| {
                    (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (dx, dy))).map({
                        let (x, y) = (r.x, r.y);
                        move |(dx, dy)| (x + dx, y + dy)
                    })
                };
                let targets: IndexSet<(i32, i32)> =
                    sim.robots[SQUAD..].iter().filter(|r| r.alive).flat_map(at).collect();
                all.extend(targets.into_iter().filter(|(x, y)| inside(*x, *y)).map(|(x, y)| Action::Lob(x, y)));
            }
        }
        all
    }
}
