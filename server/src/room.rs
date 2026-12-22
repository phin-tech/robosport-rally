//! One match: who is sitting where, and the turn cycle. The server is the referee. It deals the
//! hands, keeps every squad's orders secret until all are in, plays the turn and tells everybody
//! what happened. Nothing a client says about the board is believed, because nothing is asked.
//!
//! docs/API.md describes these messages for people writing bots. Keep it in step.

use crate::{
    accounts::RankedMatch,
    ladder, planner,
    sim::{self, Card, Orders, Sim},
};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Sender;

/// Longest wait for slow clients to finish watching a turn.
const PLAYBACK_LIMIT: Duration = Duration::from_secs(120);
/// A player whose connection drops is waited for this long before their doctrine steps in.
const GRACE: Duration = Duration::from_secs(15);
/// Allowance for orders already on their way when the time runs out.
const LAG: Duration = Duration::from_millis(250);
/// How long an abandoned match is kept for somebody to come back to.
const ABANDONED: Duration = Duration::from_secs(600);

#[derive(Clone, Deserialize, Serialize, PartialEq, Debug)]
pub struct Config {
    pub map: u8,
    pub mode: u8,
    pub turns: u8,
    /// Seconds to program a turn. 0 is no limit.
    #[serde(default)]
    pub clock: u16,
    /// Seconds each player has for the whole match, like a chess clock. 0 is no limit.
    #[serde(default)]
    pub bank: u16,
    #[serde(default)]
    pub public: bool,
}

impl Config {
    fn tidy(mut self) -> Self {
        self.map = self.map.min(2);
        self.mode = self.mode.min(2);
        self.turns = self.turns.clamp(4, 30);
        if self.clock != 0 {
            self.clock = self.clock.clamp(1, 600);
        }
        if self.bank != 0 {
            self.bank = self.bank.clamp(10, 3600);
        }
        self
    }
}

pub struct Human {
    pub conn: u64,
    pub token: String,
    /// Signed in, so the name is really theirs.
    member: bool,
    /// Signed in with an API key, so it's somebody's program and not a person at the controls.
    program: bool,
    tx: Option<Sender<String>>,
    dropped: Option<Instant>,
    orders: Option<Orders>,
    ordered: Instant,
    /// What's left on their match clock, if there is one.
    bank: Option<Duration>,
    /// Finished watching the last turn. Programs don't watch, so they always have.
    done: bool,
}

#[allow(clippy::large_enum_variant)] // four to a room, so the size doesn't matter
enum Sitter {
    Open,
    Bot,
    Human(Human),
}

impl Human {
    /// How long they had for a turn, if there's any limit.
    fn allowed(&self, clock: u16) -> Option<Duration> {
        let clock = (clock > 0).then(|| Duration::from_secs(clock.into()));
        clock.into_iter().chain(self.bank).min()
    }
    fn flagged(&self) -> bool {
        self.bank.is_some_and(|b| b.is_zero())
    }
    /// Too late for a turn that opened at `since`.
    fn late(&self, clock: u16, since: Instant) -> bool {
        self.flagged() || self.allowed(clock).is_some_and(|a| since.elapsed() > a + LAG)
    }
}

struct Seat {
    name: String,
    doctrine: Value,
    who: Sitter,
}

impl Seat {
    fn open() -> Self {
        Seat { name: String::new(), doctrine: Value::Null, who: Sitter::Open }
    }
    fn human(&self) -> Option<&Human> {
        if let Sitter::Human(h) = &self.who { Some(h) } else { None }
    }
    fn human_mut(&mut self) -> Option<&mut Human> {
        if let Sitter::Human(h) = &mut self.who { Some(h) } else { None }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Lobby,
    Programming { since: Instant },
    Playback { since: Instant },
    Finished,
}

pub struct Room {
    pub code: String,
    pub config: Config,
    pub phase: Phase,
    seats: Vec<Seat>,
    host: String,
    turn: u32,
    hands: Vec<Vec<Card>>,
    /// The game itself, from the first start on.
    sim: Option<Sim>,
    empty_since: Option<Instant>,
    ranked: Option<Ranked>,
}

struct Ranked {
    program: bool,
    /// Accounts, by seat.
    players: [i64; 2],
    result: Option<RankedMatch>,
    turns: Vec<Value>,
}

fn seed() -> u32 {
    rand::rng().random_range(1..0x7fff_ffff)
}

pub fn random_code(len: usize) -> String {
    // No vowels or look-alikes, so codes are easy to read out and never spell anything.
    const LETTERS: &[u8] = b"BCDFGHJKLMNPQRSTVWXZ";
    (0..len).map(|_| LETTERS[rand::rng().random_range(0..LETTERS.len())] as char).collect()
}

pub fn tidy_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).collect();
    let n: String = n.trim().chars().take(16).collect();
    if n.is_empty() { "Player".into() } else { n }
}

/// The planner skips any rule it doesn't know. Here a doctrine only has to be small and an object.
fn tidy_doctrine(d: Value) -> Value {
    if d.is_object() && d.to_string().len() <= 2048 { d } else { Value::Null }
}

/// A hand as it's sent out, with each card's name to save looking it up.
pub fn hand_json(hand: &[Card]) -> Value {
    hand.iter().map(|c| json!({"type": c.kind, "pri": c.pri, "name": sim::CARDS[c.kind].name})).collect()
}

/// Everything about a turn that has been played.
pub fn reveal_json(turn: u32, orders: &[Orders], hands: &[Vec<Card>], events: &[Value], sim: &Sim) -> Value {
    let hands: Vec<Value> = hands.iter().map(|h| hand_json(h)).collect();
    json!({"turn": turn, "orders": orders, "hands": hands, "events": events, "state": sim.state()})
}

/// Who is taking the seat, as far as the server knows.
#[derive(Clone, Copy, Default)]
pub struct Standing {
    pub member: bool,
    pub program: bool,
}

impl Room {
    pub fn new(code: String, config: Config) -> Self {
        Room {
            code,
            config: config.tidy(),
            phase: Phase::Lobby,
            seats: (0..4).map(|_| Seat::open()).collect(),
            host: String::new(),
            turn: 0,
            hands: vec![],
            sim: None,
            empty_since: None,
            ranked: None,
        }
    }

    /// A match the server set up, for two players who are about to join it.
    pub fn ranked(code: String, program: bool, players: [i64; 2]) -> Self {
        let ranked = Some(Ranked { program, players, result: None, turns: vec![] });
        Room { ranked, ..Room::new(code, ladder::settings(program)) }
    }

    /// The result of a ranked match, once.
    pub fn take_result(&mut self) -> Option<RankedMatch> {
        self.ranked.as_mut()?.result.take()
    }

    pub fn tell_ratings(&self, program: bool, id: i64, ratings: [(i64, i64); 2]) {
        let list: Vec<Value> = self
            .seats
            .iter()
            .zip(ratings)
            .map(|(s, (before, after))| json!({"name": s.name, "before": before, "after": after}))
            .collect();
        self.send_all(&json!({"t": "rated", "ladder": ladder::name(program), "match": id, "ratings": list}));
    }

    // --- Sending ---

    fn send(&self, seat: usize, msg: &Value) {
        if let Some(tx) = self.seats[seat].human().and_then(|h| h.tx.as_ref()) {
            // A full queue means the client has stopped reading. Its connection will time out.
            let _ = tx.try_send(msg.to_string());
        }
    }

    fn send_all(&self, msg: &Value) {
        for i in 0..self.seats.len() {
            self.send(i, msg);
        }
    }

    fn seat_of(&self, conn: u64) -> Option<usize> {
        self.seats.iter().position(|s| s.human().is_some_and(|h| h.conn == conn && h.tx.is_some()))
    }

    fn is_host(&self, conn: u64) -> bool {
        self.seat_of(conn).and_then(|s| self.seats[s].human()).is_some_and(|h| h.token == self.host)
    }

    pub fn tell_room(&self) {
        let seats: Vec<Value> = self
            .seats
            .iter()
            .map(|s| match &s.who {
                Sitter::Open => json!({"kind": "open"}),
                Sitter::Bot => json!({"kind": "bot", "name": s.name}),
                Sitter::Human(h) => {
                    json!({"kind": "human", "name": s.name, "online": h.tx.is_some(), "member": h.member, "program": h.program,
                    "host": h.token == self.host, "locked": h.orders.is_some(), "out_of_time": h.flagged()})
                }
            })
            .collect();
        for i in 0..self.seats.len() {
            self.send(
                i,
                &json!({"t": "room", "code": self.code, "config": self.config, "seats": seats,
                "you": i, "lobby": self.phase == Phase::Lobby, "ranked": self.ranked.is_some()}),
            );
        }
    }

    pub fn listing(&self) -> Option<Value> {
        let free = self.seats.iter().filter(|s| matches!(s.who, Sitter::Open)).count();
        let host = self.seats.iter().find(|s| s.human().is_some_and(|h| h.token == self.host))?;
        (self.config.public && self.phase == Phase::Lobby && free > 0).then(
            || json!({"code": self.code, "host": host.name, "map": self.config.map, "mode": self.config.mode, "clock": self.config.clock,
                "bank": self.config.bank, "free": free}),
        )
    }

    // --- Coming and going ---

    pub fn join(
        &mut self,
        conn: u64,
        name: &str,
        standing: Standing,
        doctrine: Value,
        tx: Sender<String>,
    ) -> Result<(), &'static str> {
        if self.phase != Phase::Lobby {
            return Err("That match has already started.");
        }
        let seat = self.seats.iter().position(|s| matches!(s.who, Sitter::Open)).ok_or("That room is full.")?;
        let token = random_code(24);
        if self.host.is_empty() {
            self.host = token.clone();
        }
        self.seats[seat] = Seat {
            name: tidy_name(name),
            doctrine: tidy_doctrine(doctrine),
            who: Sitter::Human(Human {
                conn,
                token: token.clone(),
                member: standing.member,
                program: standing.program,
                tx: Some(tx),
                dropped: None,
                orders: None,
                ordered: Instant::now(),
                bank: None,
                done: false,
            }),
        };
        self.empty_since = None;
        self.send(seat, &json!({"t": "joined", "code": self.code, "token": token}));
        self.tell_room();
        Ok(())
    }

    pub fn rejoin(&mut self, conn: u64, token: &str, tx: Sender<String>) -> Result<(), &'static str> {
        let seat = self
            .seats
            .iter()
            .position(|s| s.human().is_some_and(|h| h.token == token))
            .ok_or("Your seat in that match is gone.")?;
        let h = self.seats[seat].human_mut().unwrap();
        h.conn = conn;
        h.tx = Some(tx);
        h.dropped = None;
        h.done = true; // it comes back to the board as it is now, with nothing to watch
        let locked = h.orders.is_some();
        self.empty_since = None;
        self.send(seat, &json!({"t": "joined", "code": self.code, "token": token}));
        self.tell_room();
        if self.phase != Phase::Lobby {
            self.send_begin(seat);
            if let Phase::Programming { .. } = self.phase {
                self.send_turn(seat, locked);
            }
        }
        Ok(())
    }

    /// `quit` is leaving on purpose. A dropped connection keeps its seat once the match is on.
    pub fn leave(&mut self, conn: u64, quit: bool) {
        let Some(seat) = self.seat_of(conn) else {
            return;
        };
        let was_host = self.is_host(conn);
        if self.phase == Phase::Lobby {
            self.seats[seat] = Seat::open();
        } else if quit {
            self.seats[seat].who = Sitter::Bot;
            if self.ranked.is_some() && self.phase != Phase::Finished {
                // Leaving while the last turn is still being shown isn't quitting.
                match &self.sim {
                    Some(sim) if sim.over => self.finish(sim.winner, false),
                    _ => self.finish(Some(1 - seat), true),
                }
            }
        } else {
            let h = self.seats[seat].human_mut().unwrap();
            h.tx = None;
            h.dropped = Some(Instant::now());
        }
        if was_host && (quit || self.phase == Phase::Lobby) {
            let next = self.seats.iter().filter_map(Seat::human).find(|h| h.tx.is_some());
            self.host = next.map(|h| h.token.clone()).unwrap_or_default();
        }
        if !self.anyone_here() {
            self.empty_since = Some(Instant::now());
        }
        self.tell_room();
        self.advance();
    }

    fn anyone_here(&self) -> bool {
        self.seats.iter().any(|s| s.human().is_some_and(|h| h.tx.is_some()))
    }

    pub fn is_stale(&self) -> bool {
        let Some(since) = self.empty_since else {
            return false;
        };
        matches!(self.phase, Phase::Lobby | Phase::Finished)
            || !self.seats.iter().any(|s| s.human().is_some())
            || since.elapsed() > ABANDONED
    }

    // --- The host's controls ---

    pub fn configure(&mut self, conn: u64, config: Config) {
        if self.phase == Phase::Lobby && self.is_host(conn) {
            self.config = config.tidy();
            self.tell_room();
        }
    }

    pub fn set_bot(&mut self, conn: u64, seat: usize, doctrine: Value) {
        if self.phase != Phase::Lobby || !self.is_host(conn) || seat >= self.seats.len() {
            return;
        }
        if self.seats[seat].human().is_some() {
            return;
        }
        let doctrine = tidy_doctrine(doctrine);
        self.seats[seat] = if doctrine.is_null() {
            Seat::open()
        } else {
            let name = tidy_name(doctrine["name"].as_str().unwrap_or("Bot"));
            Seat { name, doctrine, who: Sitter::Bot }
        };
        self.tell_room();
    }

    pub fn start(&mut self, conn: u64) -> Result<(), &'static str> {
        if self.phase != Phase::Lobby || !self.is_host(conn) {
            return Ok(());
        }
        if self.seats.iter().filter(|s| !matches!(s.who, Sitter::Open)).count() < 2 {
            return Err("You need at least two squads. Add a bot or wait for someone to join.");
        }
        self.seats.retain(|s| !matches!(s.who, Sitter::Open));
        self.turn = 0;
        self.sim = Some(Sim::new(self.config.map.into(), self.config.mode, self.seats.len(), self.config.turns.into()));
        let bank = (self.config.bank > 0).then(|| Duration::from_secs(self.config.bank.into()));
        self.seats.iter_mut().filter_map(Seat::human_mut).for_each(|h| h.bank = bank);
        for i in 0..self.seats.len() {
            self.send_begin(i);
        }
        self.next_turn();
        Ok(())
    }

    /// Back to the lobby with the same people, after a match.
    pub fn again(&mut self, conn: u64) {
        if self.phase != Phase::Finished || !self.is_host(conn) || self.ranked.is_some() {
            return;
        }
        self.phase = Phase::Lobby;
        for s in &mut self.seats {
            if s.human().is_some_and(|h| h.tx.is_none()) {
                *s = Seat::open();
            }
        }
        while self.seats.len() < 4 {
            self.seats.push(Seat::open());
        }
        self.tell_room();
    }

    // --- The turn cycle ---

    fn send_begin(&self, seat: usize) {
        let Some(sim) = &self.sim else { return };
        let seats: Vec<Value> = self
            .seats
            .iter()
            .map(|s| json!({"name": s.name, "bot": s.human().is_none(), "program": s.human().is_some_and(|h| h.program)}))
            .collect();
        let msg = json!({"t": "begin", "config": self.config, "seats": seats, "you": seat, "ranked": self.ranked.is_some(), "board": sim.board(),
            "state": sim.state()});
        self.send(seat, &msg);
    }

    fn send_turn(&self, seat: usize, locked: bool) {
        let Some(sim) = &self.sim else { return };
        let Some(h) = self.seats[seat].human() else { return };
        let used = match self.phase {
            Phase::Programming { since } => since.elapsed(),
            _ => Duration::ZERO,
        };
        let ms = |d: Option<Duration>| d.map(|d| d.saturating_sub(used).as_millis() as u64);
        let msg = json!({"t": "turn", "turn": self.turn, "hand": hand_json(&self.hands[seat]),
            "left_ms": ms(h.allowed(self.config.clock)), "bank_ms": ms(h.bank), "locked": locked, "state": sim.state()});
        self.send(seat, &msg);
    }

    fn next_turn(&mut self) {
        self.turn += 1;
        self.hands = self.seats.iter().map(|_| sim::deal(seed())).collect();
        self.phase = Phase::Programming { since: Instant::now() };
        for i in 0..self.seats.len() {
            if let Some(h) = self.seats[i].human_mut() {
                h.orders = None;
                h.done = h.program;
            }
            self.send_turn(i, false);
        }
        self.tell_room();
    }

    /// Null takes the orders back, as long as the turn hasn't been played, and "doctrine" leaves the turn
    /// to the player's doctrine.
    pub fn orders(&mut self, conn: u64, turn: u32, orders: &Value) -> Result<(), &'static str> {
        let Some(seat) = self.seat_of(conn) else { return Ok(()) };
        let since = match self.phase {
            Phase::Programming { since } if turn == self.turn => since,
            _ => return Err("Too late: that turn isn't open."),
        };
        if self.seats[seat].human().unwrap().late(self.config.clock, since) {
            return Err("You're out of time.");
        }
        let hand = &self.hands[seat];
        let kept = match (orders, &self.sim) {
            (Value::Null, _) => None,
            (Value::String(s), Some(sim)) if s == "doctrine" => {
                Some(planner::plan(sim, seat, hand, &self.seats[seat].doctrine, seed().into()))
            }
            _ => Some(sim::read_orders(orders, hand)),
        };
        self.send(seat, &json!({"t": "accepted", "turn": turn, "orders": kept}));
        let h = self.seats[seat].human_mut().unwrap();
        h.orders = kept;
        h.ordered = Instant::now();
        self.tell_room();
        self.advance();
        Ok(())
    }

    /// The client has shown its player the turn and is ready for the next.
    pub fn done(&mut self, conn: u64, turn: u32) {
        let Some(seat) = self.seat_of(conn) else { return };
        if matches!(self.phase, Phase::Playback { .. }) && turn == self.turn {
            self.seats[seat].human_mut().unwrap().done = true;
            self.advance();
        }
    }

    /// Move on if nobody is left to wait for. Called after every change and on a timer.
    pub fn advance(&mut self) {
        if !self.anyone_here() {
            return; // everyone dropped: hold the match where it is
        }
        let waited_for = |h: &&Human| h.tx.is_some() || h.dropped.is_some_and(|d| d.elapsed() < GRACE);
        let here = || self.seats.iter().filter_map(Seat::human).filter(waited_for);
        match self.phase {
            Phase::Programming { since } => {
                if here().all(|h| h.orders.is_some() || h.late(self.config.clock, since)) {
                    self.reveal();
                }
            }
            Phase::Playback { since } if (here().all(|h| h.done) || since.elapsed() > PLAYBACK_LIMIT) => {
                self.settle();
            }
            _ => {}
        }
    }

    /// Everybody's orders are in: play the turn and show it to all.
    fn reveal(&mut self) {
        let Some(sim) = &mut self.sim else { return };
        if let Phase::Programming { since } = self.phase {
            for h in self.seats.iter_mut().filter_map(Seat::human_mut) {
                let until = if h.orders.is_some() { h.ordered } else { Instant::now() };
                h.bank = h.bank.map(|b| b.saturating_sub(until - since));
            }
        }
        let seed = seed().into();
        // A squad without orders is played by its doctrine: bots, and players who ran out of time.
        let orders: Vec<Orders> = self
            .seats
            .iter()
            .zip(&self.hands)
            .enumerate()
            .map(|(i, (s, hand))| {
                let sent = s.human().and_then(|h| h.orders);
                sent.unwrap_or_else(|| planner::plan(sim, i, hand, &s.doctrine, seed))
            })
            .collect();
        let events = sim.resolve(&orders, &self.hands);
        let mut msg = reveal_json(self.turn, &orders, &self.hands, &events, sim);
        if let Some(r) = &mut self.ranked {
            r.turns.push(msg.clone());
        }
        msg["t"] = "reveal".into();
        self.phase = Phase::Playback { since: Instant::now() };
        self.send_all(&msg);
        self.advance();
    }

    fn settle(&mut self) {
        let Some(sim) = &self.sim else { return };
        if !sim.over {
            return self.next_turn();
        }
        self.finish(sim.winner, false);
    }

    fn finish(&mut self, winner: Option<usize>, forfeit: bool) {
        let Some(sim) = &self.sim else { return };
        self.phase = Phase::Finished;
        let seat = winner.map_or(-1, |w| w as i64);
        self.send_all(&json!({"t": "finished", "winner": seat, "score": sim.score, "forfeit": forfeit}));
        if let Some(r) = &mut self.ranked {
            let Config { map, mode, .. } = self.config;
            let names: Vec<&str> = self.seats.iter().map(|s| s.name.as_str()).collect();
            let c = &self.config;
            let start = Sim::new(c.map.into(), c.mode, self.seats.len(), c.turns.into()).state();
            let replay = json!({"start": start, "players": names, "config": self.config, "board": sim.board(), "winner": seat,
                "forfeit": forfeit, "turns": std::mem::take(&mut r.turns)});
            r.result = Some(RankedMatch { program: r.program, players: r.players, map, mode, winner, replay });
        }
        self.tell_room();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{Receiver, channel};

    fn config(clock: u16) -> Config {
        Config { map: 0, mode: 0, turns: 12, clock, bank: 0, public: true }
    }
    fn read(rx: &mut Receiver<String>) -> Vec<Value> {
        let mut out = vec![];
        while let Ok(m) = rx.try_recv() {
            out.push(serde_json::from_str(&m).unwrap());
        }
        out
    }
    fn last<'a>(msgs: &'a [Value], t: &str) -> Option<&'a Value> {
        msgs.iter().rev().find(|m| m["t"] == t)
    }
    fn two() -> (Room, Receiver<String>, Receiver<String>) {
        let mut r = Room::new("TEST".into(), config(0));
        let (a, ra) = channel(64);
        let (b, rb) = channel(64);
        r.join(1, "Ann", Standing::default(), Value::Null, a).unwrap();
        r.join(2, "Bob", Standing::default(), Value::Null, b).unwrap();
        (r, ra, rb)
    }

    #[test]
    fn orders_stay_secret_until_everyone_is_in() {
        let (mut r, mut a, mut b) = two();
        r.start(1).unwrap();
        let hand_a = last(&read(&mut a), "turn").unwrap()["hand"].clone();
        let hand_b = last(&read(&mut b), "turn").unwrap()["hand"].clone();
        r.orders(1, 1, &json!([[{"c": 3.0}, {"a": "lob", "x": 1, "y": 2, "evil": "x"}, {"a": "nuke"}]])).unwrap();
        let seen = read(&mut b);
        assert!(last(&seen, "reveal").is_none());
        let text = serde_json::to_string(&seen).unwrap();
        assert!(!text.contains("\"lob\"") && !text.contains(&hand_a.to_string()));
        r.orders(2, 1, &json!([])).unwrap();
        let seen = read(&mut b);
        let rev = last(&seen, "reveal").unwrap();
        assert_eq!(rev["orders"][0][0], json!([{"c": 3}, null, null, null, null]), "a scout can't lob");
        assert_eq!(rev["hands"], json!([hand_a, hand_b]));
    }

    #[test]
    fn next_turn_waits_for_playback_and_match_ends() {
        let (mut r, _a, mut b) = two();
        r.start(1).unwrap();
        for c in [1, 2] {
            r.orders(c, 1, &json!([])).unwrap();
        }
        r.done(1, 1);
        assert_eq!(r.turn, 1);
        r.done(2, 1);
        assert_eq!(r.turn, 2);
        r.sim.as_mut().unwrap().score[1] = 5; // one checkpoint from winning
        let bob = r.sim.as_ref().unwrap().robots[3].clone();
        let sim = r.sim.as_mut().unwrap();
        let next = sim.next_checkpoint(1, 0);
        sim.tiles[sim::cell(bob.x, bob.y)] = next;
        for c in [1, 2] {
            r.orders(c, 2, &json!([])).unwrap();
        }
        assert_eq!(r.orders(1, 2, &json!([])), Err("Too late: that turn isn't open."));
        assert!(last(&read(&mut b), "finished").is_none(), "lets people watch the last turn first");
        r.done(1, 2);
        r.done(2, 2);
        let seen = read(&mut b);
        assert_eq!(last(&seen, "finished").unwrap()["winner"], 1);
        r.again(1);
        assert!(r.phase == Phase::Lobby && r.seats.len() == 4);
    }

    #[test]
    fn dropped_player_is_played_by_doctrine_and_can_return() {
        let (mut r, mut a, mut b) = two();
        let token = last(&read(&mut b), "joined").unwrap()["token"].as_str().unwrap().to_string();
        r.start(1).unwrap();
        r.leave(2, false);
        r.orders(1, 1, &json!([])).unwrap();
        assert!(last(&read(&mut a), "reveal").is_none(), "gives a dropped player a moment");
        r.seats[1].human_mut().unwrap().dropped = Some(Instant::now() - GRACE);
        r.advance();
        assert!(last(&read(&mut a), "reveal").unwrap()["orders"][1].is_array());
        r.done(1, 1);
        let (tx, mut back) = channel(64);
        assert!(r.rejoin(3, "wrong", tx.clone()).is_err());
        r.rejoin(3, &token, tx).unwrap();
        let seen = read(&mut back);
        assert_eq!(last(&seen, "begin").unwrap()["state"]["turn"], 2);
        assert_eq!(last(&seen, "turn").unwrap()["turn"], 2);
        r.orders(1, 2, &json!([])).unwrap();
        assert!(last(&read(&mut a), "reveal").is_none(), "waits for the returned player");
    }

    fn rewind(r: &mut Room, secs: u64) {
        r.phase = Phase::Programming { since: Instant::now() - Duration::from_secs(secs) };
    }

    #[test]
    fn a_turn_can_be_left_to_the_doctrine() {
        let (mut r, mut a, _b) = two();
        r.start(1).unwrap();
        r.orders(1, 1, &json!("doctrine")).unwrap();
        let seen = read(&mut a);
        let orders = &last(&seen, "accepted").unwrap()["orders"];
        assert!(orders.as_array().unwrap().iter().flat_map(|o| o.as_array().unwrap()).any(|o| !o.is_null()));
    }

    #[test]
    fn turn_clock_runs_out() {
        let (mut r, mut a, _b) = two();
        r.configure(1, config(5));
        r.start(1).unwrap();
        assert!(last(&read(&mut a), "turn").unwrap()["left_ms"].as_u64().unwrap() > 4900);
        rewind(&mut r, 4);
        r.advance();
        assert!(last(&read(&mut a), "reveal").is_none());
        rewind(&mut r, 6);
        assert_eq!(r.orders(1, 1, &json!([])), Err("You're out of time."));
        r.advance();
        assert_eq!(last(&read(&mut a), "reveal").unwrap()["orders"].as_array().unwrap().len(), 2);
    }

    /// Only your own thinking comes off your match clock, and an empty one doesn't hold anyone up.
    #[test]
    fn match_clock() {
        let (mut r, _a, mut b) = two();
        r.configure(1, Config { bank: 30, ..config(0) });
        r.start(1).unwrap();
        rewind(&mut r, 10);
        r.orders(1, 1, &json!([])).unwrap(); // Ann took 10 seconds
        rewind(&mut r, 29);
        r.seats[0].human_mut().unwrap().ordered = Instant::now() - Duration::from_secs(19);
        r.orders(2, 1, &json!([])).unwrap(); // Bob took 29
        r.done(1, 1);
        r.done(2, 1);
        let left = |r: &Room, s: usize| r.seats[s].human().unwrap().bank.unwrap().as_secs_f32().round();
        assert_eq!((left(&r, 0), left(&r, 1)), (20.0, 1.0));
        rewind(&mut r, 3);
        r.orders(1, 2, &json!([])).unwrap();
        assert_eq!(r.turn, 2);
        assert!(matches!(r.phase, Phase::Playback { .. }), "Bob's time is up");
        r.done(1, 2);
        r.done(2, 2);
        read(&mut b);
        assert_eq!(r.orders(2, 3, &json!([])), Err("You're out of time."));
        r.orders(1, 3, &json!([])).unwrap();
        assert!(last(&read(&mut b), "reveal").is_some(), "played on without him");
    }

    #[test]
    fn only_the_host_runs_the_lobby_and_the_job_passes_on() {
        let (mut r, _a, _b) = two();
        r.set_bot(2, 2, json!({"name": "X"}));
        assert!(matches!(r.seats[2].who, Sitter::Open));
        r.set_bot(1, 1, json!({"name": "X"}));
        assert!(r.seats[1].human().is_some(), "a bot can't take a person's seat");
        r.set_bot(1, 3, json!({"name": "X"}));
        r.leave(1, false);
        assert!(r.is_host(2));
        r.start(2).unwrap();
        assert_eq!(r.seats.len(), 2);
        r.leave(2, true);
        assert!(r.is_stale());
    }

    #[test]
    fn needs_two_squads() {
        let mut r = Room::new("TEST".into(), config(0));
        let (a, _ra) = channel(64);
        r.join(1, "\u{7}  ", Standing::default(), Value::Null, a).unwrap();
        assert_eq!(r.seats[0].name, "Player");
        assert!(r.start(1).is_err());
    }

    /// Two programs play a whole match with nobody confirming they've watched anything.
    #[test]
    fn programs_are_not_waited_for() {
        let mut r = Room::new("TEST".into(), config(0));
        let program = Standing { member: true, program: true };
        let (a, mut ra) = channel(1000);
        let (b, _rb) = channel(1000);
        r.join(1, "Ann", program, Value::Null, a).unwrap();
        r.join(2, "Bob", program, Value::Null, b).unwrap();
        r.start(1).unwrap();
        let mut turns = 0;
        while r.phase != Phase::Finished {
            turns += 1;
            assert!(turns <= 12);
            let all_moves = json!([[{"c": 0}, {"c": 1}], [{"c": 2}, {"c": 3}], [{"c": 4}, {"c": 5}]]);
            for c in [1, 2] {
                r.orders(c, r.turn, &all_moves).unwrap();
            }
        }
        let seen = read(&mut ra);
        assert_eq!(seen.iter().filter(|m| m["t"] == "reveal").count(), turns);
        assert!(last(&seen, "finished").is_some());
    }

    #[test]
    fn quitting_a_ranked_match_loses_it() {
        let mut r = Room::ranked("TEST".into(), false, [7, 8]);
        let (a, _ra) = channel(64);
        let (b, mut rb) = channel(64);
        r.join(1, "Ann", Standing::default(), Value::Null, a).unwrap();
        r.join(2, "Bob", Standing::default(), Value::Null, b).unwrap();
        r.start(1).unwrap();
        r.leave(1, false);
        assert!(r.take_result().is_none(), "a lost connection isn't quitting");
        r.seats[0].human_mut().unwrap().tx = Some(channel(1).0);
        r.leave(1, true);
        assert_eq!(last(&read(&mut rb), "finished").unwrap()["winner"], 1);
        let result = r.take_result().unwrap();
        assert_eq!((result.players, result.winner), ([7, 8], Some(1)));
        r.leave(2, true);
        assert!(r.take_result().is_none(), "it only counts once");

        let mut r = Room::ranked("TEST".into(), false, [7, 8]);
        r.join(1, "Ann", Standing::default(), Value::Null, channel(64).0).unwrap();
        r.join(2, "Bob", Standing::default(), Value::Null, channel(64).0).unwrap();
        r.start(1).unwrap();
        let sim = r.sim.as_mut().unwrap();
        (sim.over, sim.winner) = (true, Some(0));
        r.leave(1, true);
        assert_eq!(r.take_result().unwrap().winner, Some(0), "Ann had already won");
    }
}
