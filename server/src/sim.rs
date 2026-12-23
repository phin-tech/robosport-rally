//! The rulebook, as the server plays it. `game/sim/` holds the same rules for offline play and path
//! previews. The two must agree event for event, which `tests` here checks against games recorded
//! by Godot (`game/tests/record.gd`). Change one, change the other.

use indexmap::{IndexMap, IndexSet};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const W: i32 = 15;
pub const H: i32 = 11;
pub const REGISTERS: usize = 5;
pub const SQUAD: usize = 3;
pub const ENERGY: i32 = 4;
pub const HAND: usize = 10;
pub const SHOT_RANGE: i32 = 8;
pub const BURST_RANGE: i32 = 3;
pub const LOB_RANGE: i32 = 6;
const LAPS: i32 = 2;
/// North, east, south, west.
pub const DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

pub const RALLY: u8 = 0;
pub const SALVAGE: u8 = 1;
pub const SURVIVAL: u8 = 2;

pub struct Kind {
    pub hp: i32,
    pub dmg: i32,
    special: Action,
}
/// Scout, Trooper, Heavy.
pub const KINDS: [Kind; 3] = [
    Kind { hp: 5, dmg: 1, special: Action::Dash },
    Kind { hp: 7, dmg: 2, special: Action::Burst },
    Kind { hp: 9, dmg: 2, special: Action::Lob(0, 0) },
];

/// The top half and middle row of each board. The bottom is the top turned 180 degrees.
/// `game/sim/maps.gd` explains the letters.
const MAPS: [[&str; 6]; 3] = [
    ["AA...#...#...CC", "A..>>>>>>>>v..C", "..$..O...+.v.$.", ".#.x$..1..$v.#.", "3.....x.x..v...", "...^..R2R..v..."],
    ["AA..#.....#..CC", "A...e.....#...C", "..+..x.1.x...$.", "3.$#.......#...", "....O.$.$.O....", ".....L.2.L....."],
    ["AA.....$.....CC", "A.x....+....x.C", "....>>>>>>v....", "3.$.^.O.O.v.$..", "#...^.O1O.v...#", "....^..2..v...."],
];

fn flip(c: u8) -> u8 {
    match c {
        b'>' => b'<',
        b'<' => b'>',
        b'^' => b'v',
        b'v' => b'^',
        b'e' => b'w',
        b'w' => b'e',
        b'n' => b's',
        b's' => b'n',
        b'A' => b'B',
        b'B' => b'A',
        b'C' => b'D',
        b'D' => b'C',
        c => c,
    }
}

/// Everything a bot might want to look up, for GET /api/rules.
pub fn rules() -> Value {
    let kinds: Vec<Value> = ["scout", "trooper", "heavy"]
        .iter()
        .zip(&KINDS)
        .map(|(n, k)| json!({"name": n, "hp": k.hp, "damage": k.dmg, "special": k.special.name()}))
        .collect();
    let cards: Vec<Value> = CARDS
        .iter()
        .map(|c| {
            json!({"name": c.name, "copies": c.n, "lowest_priority": c.pri, "priority_gap": c.gap, "steps": c.steps,
                "sideways": c.side, "turns": c.turn})
        })
        .collect();
    let actions: Vec<Value> =
        [Action::Blast, Action::Guard, Action::Brace, Action::Dash, Action::Burst, Action::Lob(0, 0)]
            .iter()
            .map(|a| json!({"name": a.name(), "energy": a.cost()}))
            .collect();
    let boards: Vec<Vec<String>> = (0..MAPS.len()).map(|m| Sim::new(m, RALLY, 4, 1).board()).collect();
    json!({"registers": REGISTERS, "energy": ENERGY, "hand": HAND, "laps": LAPS, "blast_range": SHOT_RANGE,
        "burst_range": BURST_RANGE, "lob_range": LOB_RANGE, "robots": kinds, "cards": cards, "actions": actions,
        "modes": ["rally", "salvage", "survival"], "boards": boards})
}

// --- Cards ---

/// Copies in the deck, lowest priority and the gap between priorities, then what the card does.
pub struct CardType {
    n: i32,
    pri: i32,
    gap: i32,
    pub steps: i32,
    pub side: usize,
    pub turn: usize,
    label: &'static str,
    /// What the API calls it.
    pub name: &'static str,
}

impl CardType {
    /// Its lowest priority, or the next few up.
    #[allow(dead_code)] // for puzzles, which are in `engine/`
    pub fn lowest(&self, up: i32) -> i32 {
        self.pri + up * self.gap
    }
}

const fn card(
    name: &'static str,
    label: &'static str,
    (n, pri, gap): (i32, i32, i32),
    (steps, side, turn): (i32, usize, usize),
) -> CardType {
    CardType { n, pri, gap, steps, side, turn, label, name }
}

pub const CARDS: [CardType; 9] = [
    card("uturn", "U-Turn", (6, 10, 10), (0, 0, 2)),
    card("left", "Left", (14, 70, 20), (0, 0, 3)),
    card("right", "Right", (14, 80, 20), (0, 0, 1)),
    card("back", "Back up", (6, 430, 10), (-1, 0, 0)),
    card("slidel", "Slide L", (5, 495, 20), (1, 3, 0)),
    card("slider", "Slide R", (5, 505, 20), (1, 1, 0)),
    card("move1", "Move 1", (18, 601, 8), (1, 0, 0)),
    card("move2", "Move 2", (13, 752, 8), (2, 0, 0)),
    card("move3", "Move 3", (7, 863, 8), (3, 0, 0)),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Card {
    #[serde(rename = "type")]
    pub kind: usize,
    pub pri: i32,
}

/// The same small generator as `game/sim/rng.gd`.
pub struct Rng(i64);

impl Rng {
    pub fn new(seed: i64) -> Self {
        let mut r = Rng((seed ^ 0x5DEECE6) & 0x7fff_ffff);
        for _ in 0..4 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> i64 {
        self.0 = (self.0 * 1103515245 + 12345) & 0x7fff_ffff;
        self.0 >> 8
    }
    pub fn below(&mut self, n: i64) -> i64 {
        self.next() % n
    }
}

pub fn deal(seed: u32) -> Vec<Card> {
    let mut deck: Vec<Card> = CARDS
        .iter()
        .enumerate()
        .flat_map(|(kind, t)| (0..t.n).map(move |i| Card { kind, pri: t.pri + i * t.gap }))
        .collect();
    let mut rng = Rng::new(seed.into());
    for i in 0..HAND {
        let k = i + rng.below((deck.len() - i) as i64) as usize;
        deck.swap(i, k);
    }
    deck.truncate(HAND);
    deck
}

// --- Orders ---

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Blast,
    Guard,
    Brace,
    Dash,
    Burst,
    Lob(i32, i32),
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Action::Blast => "blast",
            Action::Guard => "guard",
            Action::Brace => "brace",
            Action::Dash => "dash",
            Action::Burst => "burst",
            Action::Lob(..) => "lob",
        }
    }
    pub fn cost(self) -> i32 {
        if matches!(self, Action::Burst | Action::Lob(..)) { 2 } else { 1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    Card(usize),
    Do(Action),
}

impl Serialize for Slot {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match *self {
            Slot::Card(c) => json!({ "c": c }),
            Slot::Do(Action::Lob(x, y)) => json!({"a": "lob", "x": x, "y": y}),
            Slot::Do(a) => json!({ "a": a.name() }),
        }
        .serialize(s)
    }
}

/// `orders[robot][register]` for one squad.
pub type Orders = [[Option<Slot>; REGISTERS]; SQUAD];

fn whole(v: &Value) -> Option<i64> {
    v.as_f64().map(|n| n as i64)
}

/// Reads orders that arrived from outside and drops anything the rules don't allow.
pub fn read_orders(v: &Value, hand: &[Card]) -> Orders {
    let mut out = Orders::default();
    let mut used = vec![false; hand.len()];
    for (k, tape) in out.iter_mut().enumerate() {
        let mut energy = ENERGY;
        for (r, slot) in tape.iter_mut().enumerate() {
            let s = &v[k][r];
            if let Some(c) = s.get("c").and_then(whole) {
                if let Some(u) = usize::try_from(c).ok().and_then(|c| used.get_mut(c)).filter(|u| !**u) {
                    *u = true;
                    *slot = Some(Slot::Card(c as usize));
                }
                continue;
            }
            let action = match s.get("a").and_then(Value::as_str) {
                Some("blast") => Action::Blast,
                Some("guard") => Action::Guard,
                Some("brace") => Action::Brace,
                Some("dash") => Action::Dash,
                Some("burst") => Action::Burst,
                Some("lob") => match (s.get("x").and_then(whole), s.get("y").and_then(whole)) {
                    (Some(x), Some(y)) if (0..W as i64).contains(&x) && (0..H as i64).contains(&y) => {
                        Action::Lob(x as i32, y as i32)
                    }
                    _ => continue,
                },
                _ => continue,
            };
            let basic = matches!(action, Action::Blast | Action::Guard | Action::Brace);
            let special = std::mem::discriminant(&action) == std::mem::discriminant(&KINDS[k].special);
            if (basic || special) && energy >= action.cost() {
                energy -= action.cost();
                *slot = Some(Slot::Do(action));
            }
        }
    }
    out
}

/// A hand as it's sent out, with each card's name to save looking it up.
pub fn hand_json(hand: &[Card]) -> Value {
    hand.iter().map(|c| json!({"type": c.kind, "pri": c.pri, "name": CARDS[c.kind].name})).collect()
}

/// Everything about a turn that has been played.
pub fn reveal_json(turn: u32, orders: &[Orders], hands: &[Vec<Card>], events: &[Value], sim: &Sim) -> Value {
    let hands: Vec<Value> = hands.iter().map(|h| hand_json(h)).collect();
    json!({"turn": turn, "orders": orders, "hands": hands, "events": events, "state": sim.state()})
}

// --- The game ---

#[derive(Clone, Debug)]
pub struct Robot {
    pub id: usize,
    pub seat: usize,
    pub kind: usize,
    pub x: i32,
    pub y: i32,
    pub dir: usize,
    pub hp: i32,
    pub alive: bool,
    home: usize,
}

pub struct Hit {
    pub x: i32,
    pub y: i32,
    pub id: Option<usize>,
    crate_: Option<usize>,
}

struct Hurt {
    dmg: i32,
    by: Option<usize>,
}

#[derive(Clone)]
pub struct Sim {
    pub mode: u8,
    pub turn: i32,
    pub max_turns: i32,
    pub seats: usize,
    pub tiles: Vec<u8>,
    pub crates: BTreeMap<usize, i32>,
    /// In the order the board lists it, because the planner breaks ties by it.
    pub salvage: IndexSet<usize>,
    pub robots: Vec<Robot>,
    pub score: Vec<i32>,
    pub kills: Vec<i32>,
    pub over: bool,
    pub winner: Option<usize>,

    events: Vec<Value>,
    braced: Vec<bool>,
    guards: Vec<bool>,
    /// Who last hurt or shoved each robot this turn.
    blame: Vec<Option<usize>>,
}

pub fn cell(x: i32, y: i32) -> usize {
    (y * W + x) as usize
}
pub fn at(cell: usize) -> (i32, i32) {
    (cell as i32 % W, cell as i32 / W)
}
pub fn inside(x: i32, y: i32) -> bool {
    (0..W).contains(&x) && (0..H).contains(&y)
}
pub fn belt(tile: u8) -> Option<usize> {
    b"^>v<".iter().position(|b| *b == tile)
}
pub fn emitter(tile: u8) -> Option<usize> {
    b"nesw".iter().position(|b| *b == tile)
}
fn home_dir(seat: usize) -> usize {
    [1, 3, 3, 1][seat]
}
fn seat_json(s: Option<usize>) -> i64 {
    s.map_or(-1, |s| s as i64)
}

impl Sim {
    pub fn new(map: usize, mode: u8, seats: usize, max_turns: i32) -> Self {
        let mut s = Sim {
            mode,
            turn: 1,
            max_turns,
            seats,
            tiles: vec![],
            crates: BTreeMap::new(),
            salvage: IndexSet::new(),
            robots: vec![],
            score: vec![0; seats],
            kills: vec![0; seats],
            over: false,
            winner: None,
            events: vec![],
            braced: vec![false; seats * SQUAD],
            guards: vec![false; seats * SQUAD],
            blame: vec![None; seats * SQUAD],
        };
        let mut spawns: [Vec<usize>; 4] = Default::default();
        let top: Vec<u8> = MAPS[map].concat().into_bytes();
        let bottom = top[..(5 * W) as usize].iter().rev().map(|c| flip(*c));
        for (i, c) in top.iter().copied().chain(bottom).enumerate() {
            let floor = match c {
                b'A'..=b'D' => {
                    spawns[(c - b'A') as usize].push(i);
                    true
                }
                b'x' => {
                    s.crates.insert(i, 2);
                    true
                }
                b'$' => {
                    if mode == SALVAGE {
                        s.salvage.insert(i);
                    }
                    true
                }
                b'1'..=b'3' => mode != RALLY,
                _ => false,
            };
            s.tiles.push(if floor { b'.' } else { c });
        }
        for (seat, starts) in spawns.iter().enumerate().take(seats) {
            for (kind, home) in starts.iter().copied().enumerate() {
                let (x, y) = at(home);
                let (dir, hp) = (home_dir(seat), KINDS[kind].hp);
                s.robots.push(Robot { id: seat * SQUAD + kind, seat, kind, x, y, dir, hp, alive: true, home });
            }
        }
        s
    }

    /// One turn on a board that somebody made up. A robot that isn't there counts as destroyed.
    #[allow(dead_code)] // for puzzles, which are in `engine/`
    pub fn puzzle(
        mode: u8,
        tiles: Vec<u8>,
        crates: BTreeMap<usize, i32>,
        salvage: IndexSet<usize>,
        robots: &[Option<(usize, usize)>; SQUAD * 2],
    ) -> Self {
        let mut s = Sim { tiles, crates, salvage, ..Sim::new(0, mode, 2, 1) };
        for (r, placed) in s.robots.iter_mut().zip(robots) {
            r.alive = placed.is_some();
            if let Some((square, dir)) = *placed {
                ((r.x, r.y), r.dir, r.home) = (at(square), dir, square);
            } else {
                r.hp = 0;
            }
        }
        s
    }

    /// The board as rows of characters. Crates, salvage and robots aren't on it: they're in `state`.
    pub fn board(&self) -> Vec<String> {
        self.tiles.chunks(W as usize).map(|row| String::from_utf8_lossy(row).into_owned()).collect()
    }

    /// Everything a client needs to show the game as it stands.
    pub fn state(&self) -> Value {
        let robots: Vec<Value> = self
            .robots
            .iter()
            .map(|r| json!({"id": r.id, "seat": r.seat, "kind": r.kind, "x": r.x, "y": r.y, "dir": r.dir, "hp": r.hp, "alive": r.alive}))
            .collect();
        let crates: Vec<_> = self.crates.iter().collect();
        json!({"turn": self.turn, "score": self.score, "kills": self.kills, "over": self.over,
            "winner": seat_json(self.winner), "robots": robots, "crates": crates, "salvage": self.salvage})
    }

    pub fn tile(&self, x: i32, y: i32) -> u8 {
        if inside(x, y) { self.tiles[cell(x, y)] } else { b'O' }
    }

    pub fn solid(&self, x: i32, y: i32) -> bool {
        inside(x, y) && (b"#ewns".contains(&self.tile(x, y)) || self.crates.contains_key(&cell(x, y)))
    }

    pub fn robot_at(&self, x: i32, y: i32) -> Option<usize> {
        self.robots.iter().find(|r| r.alive && r.x == x && r.y == y).map(|r| r.id)
    }

    /// The next checkpoint for a seat, as the character on the board, `ahead` checkpoints on.
    pub fn next_checkpoint(&self, seat: usize, ahead: i32) -> u8 {
        b'1' + ((self.score[seat] + ahead) % 3) as u8
    }

    pub fn trace(&self, mut x: i32, mut y: i32, dir: usize, reach: i32) -> Hit {
        for _ in 0..reach {
            x += DIRS[dir].0;
            y += DIRS[dir].1;
            if !inside(x, y) {
                break;
            }
            if self.solid(x, y) {
                return Hit { x, y, id: None, crate_: Some(cell(x, y)).filter(|c| self.crates.contains_key(c)) };
            }
            if let Some(id) = self.robot_at(x, y) {
                return Hit { x, y, id: Some(id), crate_: None };
            }
        }
        Hit { x, y, id: None, crate_: None }
    }

    /// Plays a turn and returns what happened, in order.
    pub fn resolve(&mut self, orders: &[Orders], hands: &[Vec<Card>]) -> Vec<Value> {
        self.events.clear();
        self.blame.fill(None);
        for reg in 0..REGISTERS {
            self.register(reg, orders, hands);
            if self.over {
                break;
            }
        }
        if !self.over {
            self.end_turn();
        }
        std::mem::take(&mut self.events)
    }

    /// One register with nobody watching, for searching through programs.
    #[allow(dead_code)] // for puzzles, which are in `engine/`
    pub fn quiet_register(&mut self, reg: usize, orders: &[Orders], hands: &[Vec<Card>]) {
        self.register(reg, orders, hands);
        self.events.clear();
    }

    fn register(&mut self, reg: usize, orders: &[Orders], hands: &[Vec<Card>]) {
        self.events.push(json!({"t": "reg", "r": reg}));
        self.braced.fill(false);
        self.guards.fill(false);
        let mut movers = vec![];
        let mut shooters = vec![];
        for r in self.robots.iter().filter(|r| r.alive) {
            let tie = (r.seat + self.turn as usize) % self.seats;
            match orders[r.seat][r.kind][reg] {
                None => {}
                Some(Slot::Card(c)) => {
                    let card = hands[r.seat][c];
                    movers.push((-card.pri, tie, r.id, Some(card.kind)));
                }
                Some(Slot::Do(Action::Dash)) => movers.push((-2000, tie, r.id, None)),
                Some(Slot::Do(Action::Brace)) => {
                    self.braced[r.id] = true;
                    self.events.push(json!({"t": "stance", "id": r.id, "a": "brace"}));
                }
                Some(Slot::Do(Action::Guard)) => {
                    self.guards[r.id] = true;
                    self.events.push(json!({"t": "stance", "id": r.id, "a": "guard"}));
                }
                Some(Slot::Do(shot)) => shooters.push((r.id, shot)),
            }
        }
        movers.sort();
        for (_, _, id, card) in movers {
            self.play_move(id, card);
        }
        self.belts();
        self.gears();
        self.fire(&shooters);
        self.touch();
        self.check_over();
    }

    fn play_move(&mut self, id: usize, card: Option<usize>) {
        if !self.robots[id].alive {
            return;
        }
        self.events.push(json!({"t": "play", "id": id, "label": card.map_or("Dash", |c| CARDS[c].label)}));
        let Some(c) = card.map(|c| &CARDS[c]) else {
            self.step(id, self.robots[id].dir);
            return;
        };
        if c.turn != 0 {
            let dir = (self.robots[id].dir + c.turn) % 4;
            self.robots[id].dir = dir;
            self.events.push(json!({"t": "turn", "id": id, "dir": dir}));
        }
        let dir = (self.robots[id].dir + c.side + if c.steps < 0 { 2 } else { 0 }) % 4;
        for _ in 0..c.steps.abs() {
            if !self.robots[id].alive || !self.step(id, dir) {
                break;
            }
        }
    }

    /// One square, shoving whoever is in the way. False if nothing could move.
    fn step(&mut self, id: usize, dir: usize) -> bool {
        let (dx, dy) = DIRS[dir];
        let seat = self.robots[id].seat;
        let mut line = vec![id];
        let (mut x, mut y) = (self.robots[id].x + dx, self.robots[id].y + dy);
        loop {
            let other = self.robot_at(x, y);
            if self.solid(x, y) || other.is_some_and(|o| self.braced[o]) {
                self.events.push(json!({"t": "bump", "id": id, "dir": dir}));
                return false;
            }
            let Some(other) = other else { break };
            line.push(other);
            x += dx;
            y += dy;
        }
        let mut moves = vec![];
        for &q in &line {
            let r = &mut self.robots[q];
            r.x += dx;
            r.y += dy;
            moves.push((q, r.x, r.y));
            if r.seat != seat {
                self.blame[q] = Some(seat);
            }
        }
        self.events.push(json!({"t": "move", "m": moves}));
        self.falls(&line);
        self.overwatch(&line);
        true
    }

    fn falls(&mut self, who: &[usize]) {
        for &q in who {
            let r = &self.robots[q];
            if r.alive && self.tile(r.x, r.y) == b'O' {
                self.events.push(json!({"t": "fall", "id": q, "x": r.x, "y": r.y}));
                self.destroy(q);
            }
        }
    }

    fn destroy(&mut self, id: usize) {
        let r = &mut self.robots[id];
        r.alive = false;
        r.hp = 0;
        self.guards[id] = false;
        let by = self.blame[id];
        if let Some(by) = by.filter(|b| *b != r.seat) {
            self.kills[by] += 1;
            if self.mode == SURVIVAL {
                self.score[by] += 1;
            }
        }
        self.events.push(json!({"t": "die", "id": id, "by": seat_json(by)}));
    }

    fn overwatch(&mut self, moved: &[usize]) {
        for g in 0..self.robots.len() {
            let r = self.robots[g].clone();
            if !self.guards[g] || !r.alive {
                continue;
            }
            let hit = self.trace(r.x, r.y, r.dir, SHOT_RANGE);
            let Some(id) = hit.id.filter(|id| self.robots[*id].seat != r.seat && moved.contains(id)) else { continue };
            self.guards[g] = false;
            let mut hurt = IndexMap::new();
            self.add_hurt(&mut hurt, id, KINDS[r.kind].dmg, Some(r.seat));
            self.apply(vec![shot("guard", g as i64, (r.x, r.y), (hit.x, hit.y))], hurt, IndexMap::new());
        }
    }

    fn belts(&mut self) {
        let mut want: IndexMap<usize, (i32, i32)> = IndexMap::new();
        for r in self.robots.iter().filter(|r| r.alive) {
            if let Some(b) = belt(self.tile(r.x, r.y)) {
                want.insert(r.id, (r.x + DIRS[b].0, r.y + DIRS[b].1));
            }
        }
        // Take out anyone who is blocked, until what is left can all move together.
        'again: loop {
            for (&id, &to) in &want {
                let here = (self.robots[id].x, self.robots[id].y);
                let blocked = self.solid(to.0, to.1)
                    || self.robot_at(to.0, to.1).is_some_and(|o| want.get(&o).is_none_or(|w| *w == here));
                let clash: Vec<usize> = want.iter().filter(|(i, w)| **i != id && **w == to).map(|(i, _)| *i).collect();
                if blocked || !clash.is_empty() {
                    want.retain(|i, _| *i != id && !clash.contains(i));
                    continue 'again;
                }
            }
            break;
        }
        if want.is_empty() {
            return;
        }
        let mut moves = vec![];
        for (&id, &(x, y)) in &want {
            let from = belt(self.tile(self.robots[id].x, self.robots[id].y)).unwrap_or(0);
            let to = belt(self.tile(x, y));
            let r = &mut self.robots[id];
            (r.x, r.y) = (x, y);
            // A bend in the belt turns its passengers.
            if let Some(bend) = to.map(|to| (to + 4 - from) % 4).filter(|b| b % 2 == 1) {
                r.dir = (r.dir + bend) % 4;
            }
            moves.push((id, x, y, r.dir));
        }
        self.events.push(json!({"t": "belt", "m": moves}));
        let moved: Vec<usize> = want.into_keys().collect();
        self.falls(&moved);
        self.overwatch(&moved);
    }

    fn gears(&mut self) {
        let mut turns = vec![];
        for i in 0..self.robots.len() {
            let r = &self.robots[i];
            let by = match self.tile(r.x, r.y) {
                b'R' if r.alive => 1,
                b'L' if r.alive => 3,
                _ => continue,
            };
            let dir = (r.dir + by) % 4;
            self.robots[i].dir = dir;
            turns.push((i, dir));
        }
        if !turns.is_empty() {
            self.events.push(json!({"t": "gear", "m": turns}));
        }
    }

    fn add_hurt(&self, hurt: &mut IndexMap<usize, Hurt>, id: usize, dmg: i32, seat: Option<usize>) {
        let h = hurt.entry(id).or_insert(Hurt { dmg: 0, by: seat });
        h.dmg += dmg;
        if seat.is_some_and(|s| s != self.robots[id].seat) {
            h.by = seat;
        }
    }

    /// All shots land together, so two robots can destroy each other.
    fn fire(&mut self, shooters: &[(usize, Action)]) {
        let mut shots = vec![];
        let mut hurt = IndexMap::new();
        let mut broke: IndexMap<usize, i32> = IndexMap::new();
        for &(id, action) in shooters {
            let r = self.robots[id].clone();
            if !r.alive {
                continue;
            }
            let dmg = KINDS[r.kind].dmg;
            let mut land = |hit: &Hit| {
                if let Some(q) = hit.id {
                    self.add_hurt(&mut hurt, q, dmg, Some(r.seat));
                } else if let Some(c) = hit.crate_ {
                    *broke.entry(c).or_default() += 1;
                }
            };
            match action {
                Action::Blast => {
                    let hit = self.trace(r.x, r.y, r.dir, SHOT_RANGE);
                    shots.push(shot("blast", id as i64, (r.x, r.y), (hit.x, hit.y)));
                    land(&hit);
                }
                Action::Burst => {
                    let side = DIRS[(r.dir + 1) % 4];
                    for lane in [-1, 0, 1] {
                        let (x, y) = (r.x + side.0 * lane, r.y + side.1 * lane);
                        if lane != 0 && self.solid(x, y) {
                            continue;
                        }
                        let hit = self.trace(x, y, r.dir, BURST_RANGE);
                        shots.push(shot("burst", id as i64, (x, y), (hit.x, hit.y)));
                        land(&hit);
                    }
                }
                Action::Lob(x, y) => {
                    if (x - r.x).abs() + (y - r.y).abs() > LOB_RANGE {
                        self.events.push(json!({"t": "fizzle", "id": id}));
                        continue;
                    }
                    shots.push(shot("lob", id as i64, (r.x, r.y), (x, y)));
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (tx, ty) = (x + dx, y + dy);
                            let power = if dx == 0 && dy == 0 { 3 } else { 1 };
                            if inside(tx, ty) && self.crates.contains_key(&cell(tx, ty)) {
                                *broke.entry(cell(tx, ty)).or_default() += power;
                            }
                            if let Some(q) = self.robot_at(tx, ty) {
                                self.add_hurt(&mut hurt, q, power, Some(r.seat));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for i in 0..self.tiles.len() {
            if let Some(d) = emitter(self.tiles[i]) {
                let (x, y) = at(i);
                let hit = self.trace(x, y, d, W);
                shots.push(shot("laser", -1, (x, y), (hit.x, hit.y)));
                if let Some(q) = hit.id {
                    self.add_hurt(&mut hurt, q, 1, None);
                }
            }
        }
        self.apply(shots, hurt, broke);
    }

    fn apply(&mut self, shots: Vec<Value>, hurt: IndexMap<usize, Hurt>, broke: IndexMap<usize, i32>) {
        if shots.is_empty() {
            return;
        }
        let mut hits = vec![];
        let mut dead = vec![];
        for (id, h) in hurt {
            let dmg = if self.braced[id] { h.dmg / 2 } else { h.dmg };
            let r = &mut self.robots[id];
            if h.by.is_some_and(|b| b != r.seat) {
                self.blame[id] = h.by;
            }
            r.hp = (r.hp - dmg).max(0);
            hits.push((id, dmg, r.hp));
            if r.hp == 0 {
                dead.push(id);
            }
        }
        let mut smashed = vec![];
        for (c, power) in broke {
            let left = self.crates[&c] - power;
            smashed.push((c, left.max(0)));
            if left > 0 {
                self.crates.insert(c, left);
            } else {
                self.crates.remove(&c);
            }
        }
        self.events.push(json!({"t": "fire", "shots": shots, "hits": hits, "crates": smashed}));
        for id in dead {
            self.destroy(id);
        }
    }

    /// Whatever a robot is standing on when the smoke clears.
    fn touch(&mut self) {
        for i in 0..self.robots.len() {
            let r = &mut self.robots[i];
            if !r.alive {
                continue;
            }
            let c = cell(r.x, r.y);
            if self.tiles[c] == b'+' && r.hp < KINDS[r.kind].hp {
                r.hp += 1;
                self.events.push(json!({"t": "heal", "id": i, "hp": r.hp}));
            }
            if self.salvage.shift_remove(&c) {
                self.point(i);
            }
        }
        if self.mode == RALLY {
            // One checkpoint per squad per register.
            for seat in 0..self.seats {
                let want = self.next_checkpoint(seat, 0);
                let there = |r: &&Robot| r.alive && r.seat == seat && self.tile(r.x, r.y) == want;
                if let Some(id) = self.robots.iter().find(there).map(|r| r.id) {
                    self.point(id);
                }
            }
        }
    }

    fn point(&mut self, id: usize) {
        let Robot { seat, x, y, .. } = self.robots[id];
        self.score[seat] += 1;
        self.events.push(json!({"t": "score", "id": id, "seat": seat, "x": x, "y": y, "score": self.score[seat]}));
    }

    fn check_over(&mut self) {
        match self.mode {
            RALLY if self.score.iter().any(|s| *s >= 3 * LAPS) => self.finish(),
            SALVAGE if self.salvage.is_empty() => self.finish(),
            SURVIVAL => {
                let left: Vec<usize> =
                    (0..self.seats).filter(|s| self.robots.iter().any(|r| r.alive && r.seat == *s)).collect();
                if left.len() <= 1 {
                    self.end(left.first().copied());
                }
            }
            _ => {}
        }
    }

    /// Score, then robots destroyed, then health left. Still level is a draw.
    fn finish(&mut self) {
        let rank = |seat: usize| {
            let hp: i32 = self.robots.iter().filter(|r| r.seat == seat).map(|r| r.hp).sum();
            self.score[seat] * 10000 + self.kills[seat] * 100 + hp
        };
        let best = (0..self.seats).map(rank).max().unwrap_or(0);
        let mut top = (0..self.seats).filter(|s| rank(*s) == best);
        let winner = top.next().filter(|_| top.next().is_none());
        self.end(winner);
    }

    fn end(&mut self, winner: Option<usize>) {
        self.over = true;
        self.winner = winner;
        self.events.push(json!({"t": "over", "winner": seat_json(winner)}));
    }

    fn end_turn(&mut self) {
        if self.turn >= self.max_turns {
            return self.finish();
        }
        self.turn += 1;
        if self.mode == SURVIVAL {
            return;
        }
        for i in 0..self.robots.len() {
            if self.robots[i].alive {
                continue;
            }
            let (x, y) = at(self.free_near(self.robots[i].home));
            let r = &mut self.robots[i];
            (r.x, r.y, r.dir, r.hp, r.alive) = (x, y, home_dir(r.seat), KINDS[r.kind].hp, true);
            self.events.push(json!({"t": "respawn", "id": i, "x": x, "y": y, "dir": r.dir}));
        }
    }

    fn free_near(&self, home: usize) -> usize {
        let (hx, hy) = at(home);
        (0..self.tiles.len())
            .filter(|i| {
                let (x, y) = at(*i);
                self.tiles[*i] == b'.' && !self.crates.contains_key(i) && self.robot_at(x, y).is_none()
            })
            .min_by_key(|i| {
                let (x, y) = at(*i);
                (x - hx).abs() + (y - hy).abs()
            })
            .unwrap_or(home)
    }
}

fn shot(kind: &str, id: i64, from: (i32, i32), to: (i32, i32)) -> Value {
    json!({"k": kind, "id": id, "x0": from.0, "y0": from.1, "x1": to.0, "y1": to.1})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner;

    /// Every turn of games Godot recorded must come out the same here: hands, bots' plans, which
    /// orders are allowed, every event, and the board afterwards.
    #[test]
    fn agrees_with_godot() {
        let path = std::env::var("RALLY_RECORDING").unwrap_or("tests/recording.jsonl".into());
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let (mut turns, mut kinds) = (0, std::collections::BTreeSet::new());
        for (g, line) in text.lines().enumerate() {
            let game: Value = serde_json::from_str(line).unwrap();
            let int = |k: &str| game[k].as_u64().unwrap() as usize;
            let mut sim = Sim::new(int("map"), int("mode") as u8, int("seats"), int("max_turns") as i32);
            assert_eq!(sim.state(), game["start"], "game {g} start");
            for t in game["turns"].as_array().unwrap() {
                let place = format!("game {g} turn {}", sim.turn);
                let hands: Vec<Vec<Card>> =
                    t["hand_seeds"].as_array().unwrap().iter().map(|s| deal(s.as_u64().unwrap() as u32)).collect();
                assert_eq!(json!(hands), t["hands"], "{place} hands");
                let mut orders = vec![];
                for (seat, hand) in hands.iter().enumerate() {
                    let sent = &t["sent"][seat];
                    let seed = t["seed"].as_i64().unwrap();
                    orders.push(if sent.is_null() {
                        planner::plan(&sim, seat, hand, &game["doctrines"][seat], seed)
                    } else {
                        read_orders(sent, hand)
                    });
                }
                assert_eq!(json!(orders), t["orders"], "{place} orders");
                let events = sim.resolve(&orders, &hands);
                let want = t["events"].as_array().unwrap();
                for (i, (a, b)) in events.iter().zip(want).enumerate() {
                    assert_eq!(a, b, "{place} event {i}");
                    kinds.insert(a["t"].as_str().unwrap().to_string());
                }
                assert_eq!(events.len(), want.len(), "{place}");
                assert_eq!(sim.state(), t["state"], "{place} state");
                turns += 1;
            }
            assert!(sim.over, "game {g} finished");
        }
        println!("{turns} turns agree, covering {kinds:?}");
        for k in ["bump", "move", "fall", "belt", "gear", "fire", "die", "heal", "score", "respawn", "fizzle", "stance"]
        {
            assert!(kinds.contains(k), "the recording never shows a {k}");
        }
    }
}
