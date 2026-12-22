//! The computer player: a doctrine's rules pick what each robot is up to, and a beam search picks the
//! program. A port of `game/ai/`, checked against it by the same recordings as the rules.

use crate::sim::*;
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::HashSet;

const FAR: i32 = 99;
/// How likely a target is still there, by register, in percent.
const ODDS: [i32; REGISTERS] = [100, 75, 55, 40, 30];
const BEAMS: [usize; 3] = [2, 8, 24];
const MAX_RULES: usize = 8;
const CONDITIONS: [&str; 13] = [
    "always",
    "hurt",
    "healthy",
    "enemy_near",
    "enemy_far",
    "enemy_ahead",
    "winning",
    "losing",
    "late",
    "is_scout",
    "is_trooper",
    "is_heavy",
    "ally_down",
];
const BEHAVIOURS: [&str; 9] = ["objective", "hunt", "finish", "leader", "shove", "snipe", "hold", "repair", "flee"];

struct Planner<'a> {
    sim: &'a Sim,
    seat: usize,
    hand: &'a [Card],
    beam: usize,
    rng: Rng,
    enemy: IndexMap<usize, &'a Robot>,
    friend: HashSet<usize>,
    laser: HashSet<usize>,
    claimed: HashSet<usize>,
}

struct Aim {
    fields: Vec<Vec<i32>>,
    gap: i32,
    pull: i32,
    shoot: i32,
    shove: i32,
    guard: i32,
    prize: i32,
}

#[derive(Clone)]
struct Node {
    x: i32,
    y: i32,
    dir: usize,
    gain: i32,
    used: u32,
    energy: i32,
    slots: [Option<Slot>; REGISTERS],
    stage: usize,
    value: i32,
}

/// Orders for one squad. An unreadable doctrine just goes for the objective.
pub fn plan(sim: &Sim, seat: usize, hand: &[Card], doctrine: &Value, seed: i64) -> Orders {
    let chip = doctrine["chip"].as_f64().map_or(1, |c| (c as i64).clamp(0, 2) as usize);
    let rules: Vec<(&str, &str)> = doctrine["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_RULES)
        .filter_map(|r| Some((r["if"].as_str()?, r["do"].as_str()?)))
        .filter(|(i, d)| CONDITIONS.contains(i) && BEHAVIOURS.contains(d))
        .collect();
    let mut p = Planner {
        sim,
        seat,
        hand,
        beam: BEAMS[chip],
        rng: Rng::new(seed + seat as i64 * 7919),
        enemy: IndexMap::new(),
        friend: HashSet::new(),
        laser: HashSet::new(),
        claimed: HashSet::new(),
    };
    p.look();
    let mut out = Orders::default();
    let (mut used, mut runners) = (0, 0);
    for (k, tape) in out.iter_mut().enumerate() {
        let r = &sim.robots[seat * SQUAD + k];
        if !r.alive {
            continue;
        }
        let doing = rules.iter().find(|(c, _)| holds(c, sim, r)).map_or("objective", |(_, d)| d);
        let best = p.search(r, doing, used, runners);
        if doing == "objective" {
            runners += 1;
        }
        *tape = best.slots;
        used = best.used;
        p.friend.insert(cell(best.x, best.y));
    }
    out
}

fn holds(condition: &str, s: &Sim, r: &Robot) -> bool {
    let nearest = s
        .robots
        .iter()
        .filter(|q| q.seat != r.seat && q.alive)
        .map(|q| (q.x - r.x).abs() + (q.y - r.y).abs())
        .min()
        .unwrap_or(99);
    let best_other = (0..s.seats).filter(|t| *t != r.seat).map(|t| s.score[t]).max().unwrap_or(-1);
    match condition {
        "always" => true,
        "hurt" => r.hp * 2 <= KINDS[r.kind].hp,
        "healthy" => r.hp == KINDS[r.kind].hp,
        "enemy_near" => nearest <= 4,
        "enemy_far" => nearest > 6,
        "enemy_ahead" => s.trace(r.x, r.y, r.dir, SHOT_RANGE).id.is_some_and(|id| s.robots[id].seat != r.seat),
        "winning" => s.score[r.seat] > best_other,
        "losing" => s.score[r.seat] < best_other,
        "late" => s.turn > s.max_turns - 3,
        "is_scout" => r.kind == 0,
        "is_trooper" => r.kind == 1,
        "is_heavy" => r.kind == 2,
        "ally_down" => s.robots.iter().any(|q| q.seat == r.seat && !q.alive),
        _ => false,
    }
}

impl Planner<'_> {
    fn look(&mut self) {
        for r in self.sim.robots.iter().filter(|r| r.alive) {
            if r.seat == self.seat {
                self.friend.insert(cell(r.x, r.y));
            } else {
                self.enemy.insert(cell(r.x, r.y), r);
            }
        }
        for (i, t) in self.sim.tiles.iter().enumerate() {
            let Some(d) = emitter(*t) else { continue };
            let (mut x, mut y) = at(i);
            loop {
                x += DIRS[d].0;
                y += DIRS[d].1;
                if !inside(x, y) || self.sim.solid(x, y) {
                    break;
                }
                self.laser.insert(cell(x, y));
            }
        }
    }

    /// Walking distance from every square to the nearest goal.
    fn field(&self, goals: impl IntoIterator<Item = usize>) -> Vec<i32> {
        let mut out = vec![FAR; self.sim.tiles.len()];
        let mut queue: Vec<usize> = goals.into_iter().collect();
        for g in &queue {
            out[*g] = 0;
        }
        let mut head = 0;
        while head < queue.len() {
            let i = queue[head];
            head += 1;
            let (x, y) = at(i);
            for d in DIRS {
                let (x, y) = (x + d.0, y + d.1);
                if !inside(x, y) || self.sim.solid(x, y) || self.sim.tile(x, y) == b'O' {
                    continue;
                }
                let j = cell(x, y);
                if out[j] == FAR {
                    out[j] = out[i] + 1;
                    queue.push(j);
                }
            }
        }
        out
    }

    fn cells(&self, tile: u8) -> Vec<usize> {
        (0..self.sim.tiles.len()).filter(|i| self.sim.tiles[*i] == tile).collect()
    }

    fn aim(&mut self, r: &Robot, mut doing: &str, runners: i32) -> Aim {
        let mut aim = Aim { fields: vec![], gap: 0, pull: 10, shoot: 6, shove: 25, guard: 2, prize: 0 };
        let survival = self.sim.mode == SURVIVAL;
        if doing == "objective" && survival {
            doing = "hunt";
        }
        if doing == "repair" && (r.hp == KINDS[r.kind].hp || self.cells(b'+').is_empty()) {
            doing = if survival { "hunt" } else { "objective" };
        }
        if self.enemy.is_empty() && doing != "repair" {
            doing = "objective";
        }
        let here = cell(r.x, r.y);
        match doing {
            "objective" => {
                aim.prize = 70;
                if self.sim.mode == RALLY {
                    // The first runner takes the next checkpoint, the second waits at the one after.
                    for i in 0..3 {
                        aim.fields.push(self.field(self.cells(self.sim.next_checkpoint(self.seat, runners + i))));
                    }
                    if runners > 0 {
                        aim.prize = 0;
                    }
                } else if self.sim.mode == SALVAGE && !self.sim.salvage.is_empty() {
                    let from = self.field([here]);
                    let left = &self.sim.salvage;
                    // min_by_key keeps the first of equals, as the original does.
                    let near = left.iter().filter(|c| !self.claimed.contains(*c)).min_by_key(|c| from[**c]);
                    let near = near.copied().unwrap_or(left[0]);
                    aim.fields = vec![self.field([near]), self.field(left.iter().copied().filter(|c| *c != near))];
                    self.claimed.insert(near);
                }
            }
            "repair" => {
                aim.fields = vec![self.field(self.cells(b'+'))];
                aim.shoot = 3;
            }
            "hunt" | "finish" | "leader" | "shove" => {
                let target = self.enemy.values().min_by_key(|q| (self.rank(q, r, doing), q.id)).unwrap();
                aim.fields = vec![self.field([cell(target.x, target.y)])];
                aim.gap = if doing == "shove" { 1 } else { 3 };
                aim.shoot = 9;
                aim.pull = 7;
                if doing == "shove" {
                    aim.shove = 80;
                }
            }
            "snipe" => {
                aim.fields = vec![self.field(self.enemy.keys().copied())];
                aim.gap = 6;
                aim.shoot = 11;
                aim.guard = 5;
            }
            "hold" => {
                aim.fields = vec![self.field([here])];
                aim.guard = 9;
                aim.shoot = 9;
            }
            _ => {
                aim.fields = vec![self.field(self.enemy.keys().copied())];
                aim.gap = 12;
                aim.shoot = 3;
            }
        }
        aim
    }

    /// Lower is a better target.
    fn rank(&self, q: &Robot, r: &Robot, doing: &str) -> i32 {
        let dist = (q.x - r.x).abs() + (q.y - r.y).abs();
        match doing {
            "finish" => q.hp * 3 + dist,
            "leader" => dist - self.sim.score[q.seat] * 100,
            "shove" => dist + if DIRS.iter().any(|d| self.sim.tile(q.x + d.0, q.y + d.1) == b'O') { 0 } else { 5 },
            _ => dist,
        }
    }

    fn search(&mut self, r: &Robot, doing: &str, used: u32, runners: i32) -> Node {
        let aim = self.aim(r, doing, runners);
        self.friend.remove(&cell(r.x, r.y));
        let (x, y, dir) = (r.x, r.y, r.dir);
        let start = Node { x, y, dir, gain: 0, used, energy: ENERGY, slots: [None; 5], stage: 0, value: 0 };
        let mut nodes = vec![start];
        for reg in 0..REGISTERS {
            let mut next = vec![];
            for n in &nodes {
                self.grow(n, r, reg, &aim, &mut next);
            }
            for n in &mut next {
                n.value = n.gain + self.worth(n, &aim) + self.rng.below(4) as i32;
            }
            next.sort_by_key(|n| std::cmp::Reverse(n.value)); // stable, so equals stay in order
            let mut seen = HashSet::new();
            next.retain(|n| seen.insert((n.x, n.y, n.dir, n.used, n.energy)));
            next.truncate(self.beam);
            nodes = next;
        }
        nodes.swap_remove(0)
    }

    fn grow(&self, n: &Node, r: &Robot, reg: usize, aim: &Aim, out: &mut Vec<Node>) {
        const STAY: (i32, usize, usize) = (0, 0, 0);
        let mut settle =
            |slot: Option<Slot>, go: (i32, usize, usize)| out.extend(self.settle(n, r, reg, aim, slot, go));
        settle(None, STAY);
        let mut tried = [false; CARDS.len()];
        for (c, card) in self.hand.iter().enumerate() {
            if n.used & (1 << c) != 0 || std::mem::replace(&mut tried[card.kind], true) {
                continue;
            }
            let t = &CARDS[card.kind];
            settle(Some(Slot::Card(c)), (t.steps, t.side, t.turn));
        }
        if n.energy >= 1 {
            settle(Some(Slot::Do(Action::Blast)), STAY);
            settle(Some(Slot::Do(Action::Guard)), STAY);
            if r.kind == 0 {
                settle(Some(Slot::Do(Action::Dash)), (1, 0, 0));
            }
        }
        if n.energy >= 2 {
            if r.kind == 1 {
                settle(Some(Slot::Do(Action::Burst)), STAY);
            } else if r.kind == 2 {
                for (x, y) in self.enemy.keys().map(|c| at(*c)) {
                    if (x - n.x).abs() + (y - n.y).abs() <= LOB_RANGE {
                        settle(Some(Slot::Do(Action::Lob(x, y))), STAY);
                    }
                }
            }
        }
    }

    /// Play one slot for a lone robot and see where it ends up. Nothing if it falls off.
    fn settle(
        &self,
        n: &Node,
        r: &Robot,
        reg: usize,
        aim: &Aim,
        slot: Option<Slot>,
        (steps, side, turn): (i32, usize, usize),
    ) -> Option<Node> {
        let sim = self.sim;
        let mut o = n.clone();
        o.dir = (o.dir + turn) % 4;
        let way = DIRS[(o.dir + side + if steps < 0 { 2 } else { 0 }) % 4];
        for _ in 0..steps.abs() {
            let (tx, ty) = (o.x + way.0, o.y + way.1);
            // Off the board, the square's number belongs to some other square. The original looks
            // there too, before it notices the drop.
            let key = ty * W + tx;
            let friend = usize::try_from(key).is_ok_and(|k| self.friend.contains(&k));
            if sim.solid(tx, ty) || friend {
                o.gain -= 2;
                break;
            }
            if sim.tile(tx, ty) == b'O' {
                return None;
            }
            if self.enemy.contains_key(&cell(tx, ty)) {
                let (bx, by) = (tx + way.0, ty + way.1);
                let behind = usize::try_from(by * W + bx).is_ok_and(|k| self.enemy.contains_key(&k));
                if sim.solid(bx, by) || behind {
                    break;
                }
                o.gain += (if sim.tile(bx, by) == b'O' { aim.shove } else { 1 }) * ODDS[reg] / 100;
            }
            (o.x, o.y) = (tx, ty);
        }
        if let Some(b) = belt(sim.tile(o.x, o.y)) {
            let (tx, ty) = (o.x + DIRS[b].0, o.y + DIRS[b].1);
            let taken =
                usize::try_from(ty * W + tx).is_ok_and(|k| self.friend.contains(&k) || self.enemy.contains_key(&k));
            if !sim.solid(tx, ty) && !taken {
                if sim.tile(tx, ty) == b'O' {
                    return None;
                }
                (o.x, o.y) = (tx, ty);
                if let Some(bend) = belt(sim.tile(tx, ty)).map(|to| (to + 4 - b) % 4).filter(|b| b % 2 == 1) {
                    o.dir = (o.dir + bend) % 4;
                }
            }
        }
        match sim.tile(o.x, o.y) {
            b'R' => o.dir = (o.dir + 1) % 4,
            b'L' => o.dir = (o.dir + 3) % 4,
            _ => {}
        }
        let here = cell(o.x, o.y);
        if self.laser.contains(&here) {
            o.gain -= 7;
        }
        match slot {
            Some(Slot::Card(c)) => o.used |= 1 << c,
            Some(Slot::Do(a)) => {
                o.energy -= a.cost();
                o.gain += self.shot_value(a, r, &o, aim) * ODDS[reg] / 100;
            }
            None => {}
        }
        if aim.gap == 0 && aim.prize > 0 && aim.fields.get(o.stage).is_some_and(|f| f[here] == 0) {
            o.gain += aim.prize - reg as i32 * 3;
            o.stage += 1;
        }
        o.slots[reg] = slot;
        Some(o)
    }

    fn shot_value(&self, action: Action, r: &Robot, o: &Node, aim: &Aim) -> i32 {
        let dmg = KINDS[r.kind].dmg;
        match action {
            Action::Blast => self.lane(o.x, o.y, o.dir, SHOT_RANGE, dmg, aim),
            Action::Guard => aim.guard + self.lane(o.x, o.y, o.dir, SHOT_RANGE, dmg, aim) / 3,
            Action::Burst => {
                let side = DIRS[(o.dir + 1) % 4];
                [-1, 0, 1]
                    .into_iter()
                    .map(|lane| (lane, o.x + side.0 * lane, o.y + side.1 * lane))
                    .filter(|(lane, x, y)| *lane == 0 || !self.sim.solid(*x, *y))
                    .map(|(_, x, y)| self.lane(x, y, o.dir, BURST_RANGE, dmg, aim))
                    .sum()
            }
            Action::Lob(x, y) => {
                let mut total = 0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (tx, ty) = (x + dx, y + dy);
                        if !inside(tx, ty) {
                            continue;
                        }
                        let power = if dx == 0 && dy == 0 { 3 } else { 1 };
                        let c = cell(tx, ty);
                        if let Some(q) = self.enemy.get(&c) {
                            total += power * aim.shoot + if q.hp <= power { 15 } else { 0 };
                        }
                        if self.friend.contains(&c) || (tx, ty) == (o.x, o.y) {
                            total -= power * 12;
                        }
                    }
                }
                total
            }
            _ => 0,
        }
    }

    fn lane(&self, mut x: i32, mut y: i32, dir: usize, reach: i32, dmg: i32, aim: &Aim) -> i32 {
        for _ in 0..reach {
            x += DIRS[dir].0;
            y += DIRS[dir].1;
            if !inside(x, y) || self.sim.solid(x, y) {
                return -1;
            }
            let c = cell(x, y);
            if self.friend.contains(&c) {
                return -dmg * 12;
            }
            if let Some(q) = self.enemy.get(&c) {
                return dmg * aim.shoot + if q.hp <= dmg { 15 } else { 0 };
            }
        }
        -1
    }

    /// How good it is to finish the turn here.
    fn worth(&self, n: &Node, aim: &Aim) -> i32 {
        let Some(f) = aim.fields.get(n.stage) else { return 0 };
        let here = f[cell(n.x, n.y)];
        if here == FAR {
            return -400;
        }
        let mut v = -(here - aim.gap).abs() * aim.pull;
        let (ax, ay) = (n.x + DIRS[n.dir].0, n.y + DIRS[n.dir].1);
        if inside(ax, ay) && f[cell(ax, ay)] < here {
            v += aim.pull / 2;
        }
        // Standing beside a drop invites a shove.
        v - 2 * DIRS.iter().filter(|d| self.sim.tile(n.x + d.0, n.y + d.1) == b'O').count() as i32
    }
}
