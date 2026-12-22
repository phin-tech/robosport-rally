//! One match: who is sitting where, and the turn cycle. The server never works out what happens on
//! the board. It keeps every squad's orders and hand secret until all are in, then hands the same
//! orders to every client, and each client runs the same rules on them.

use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Sender;

const REGISTERS: usize = 5;
const SQUAD: usize = 3;
/// Longest wait for slow clients to finish watching a turn.
const PLAYBACK_LIMIT: Duration = Duration::from_secs(120);
/// A player whose connection drops is waited for this long before their doctrine steps in.
const GRACE: Duration = Duration::from_secs(15);
/// How long an abandoned match is kept for somebody to come back to.
const ABANDONED: Duration = Duration::from_secs(600);

#[derive(Clone, Deserialize, Serialize, PartialEq, Debug)]
pub struct Config {
    pub map: u8,
    pub mode: u8,
    pub turns: u8,
    /// Seconds to program a turn. 0 is no limit.
    pub clock: u16,
    #[serde(default)]
    pub public: bool,
}

impl Config {
    fn tidy(mut self) -> Self {
        self.map = self.map.min(2);
        self.mode = self.mode.min(2);
        self.turns = self.turns.clamp(4, 30);
        if self.clock != 0 {
            self.clock = self.clock.clamp(20, 600);
        }
        self
    }
}

pub struct Human {
    pub conn: u64,
    pub token: String,
    /// Signed in, so the name is really theirs.
    member: bool,
    tx: Option<Sender<String>>,
    dropped: Option<Instant>,
    orders: Option<Value>,
    done: Option<Report>,
}

#[derive(Clone, PartialEq, Debug)]
struct Report {
    hash: String,
    over: bool,
    winner: i64,
}

enum Sitter {
    Open,
    Bot,
    Human(Human),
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
    Programming { deadline: Option<Instant> },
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
    hand_seeds: Vec<u32>,
    history: Vec<Value>,
    empty_since: Option<Instant>,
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

/// Clients check doctrines rule by rule. Here it only has to be small and an object.
fn tidy_doctrine(d: Value) -> Value {
    if d.is_object() && d.to_string().len() <= 2048 { d } else { Value::Null }
}

/// Rebuild orders from the parts we recognise, so nothing else is passed on to other players.
fn tidy_orders(v: &Value) -> Value {
    let small = |v: &Value| v.as_f64().filter(|n| (0.0..100.0).contains(n)).map(|n| n as i64);
    let slot = |s: &Value| -> Value {
        if let Some(c) = s.get("c").and_then(small) {
            return json!({ "c": c });
        }
        match s.get("a").and_then(Value::as_str) {
            Some("lob") => match (s.get("x").and_then(small), s.get("y").and_then(small)) {
                (Some(x), Some(y)) => json!({"a": "lob", "x": x, "y": y}),
                _ => Value::Null,
            },
            Some(a @ ("blast" | "guard" | "brace" | "dash" | "burst")) => json!({ "a": a }),
            _ => Value::Null,
        }
    };
    (0..SQUAD).map(|k| (0..REGISTERS).map(|r| slot(&v[k][r])).collect::<Value>()).collect()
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
            hand_seeds: vec![],
            history: vec![],
            empty_since: None,
        }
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
                Sitter::Bot => json!({"kind": "bot", "name": s.name, "doctrine": s.doctrine}),
                Sitter::Human(h) => {
                    json!({"kind": "human", "name": s.name, "online": h.tx.is_some(), "member": h.member,
                    "host": h.token == self.host, "locked": h.orders.is_some()})
                }
            })
            .collect();
        for i in 0..self.seats.len() {
            self.send(
                i,
                &json!({"t": "room", "code": self.code, "config": self.config, "seats": seats,
                "you": i, "lobby": self.phase == Phase::Lobby}),
            );
        }
    }

    pub fn listing(&self) -> Option<Value> {
        let free = self.seats.iter().filter(|s| matches!(s.who, Sitter::Open)).count();
        let host = self.seats.iter().find(|s| s.human().is_some_and(|h| h.token == self.host))?;
        (self.config.public && self.phase == Phase::Lobby && free > 0).then(
            || json!({"code": self.code, "host": host.name, "map": self.config.map, "mode": self.config.mode, "free": free}),
        )
    }

    // --- Coming and going ---

    pub fn join(
        &mut self,
        conn: u64,
        name: &str,
        member: bool,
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
                member,
                tx: Some(tx),
                dropped: None,
                orders: None,
                done: None,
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
        h.done = None;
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
        self.history.clear();
        self.turn = 0;
        for i in 0..self.seats.len() {
            self.send_begin(i);
        }
        self.next_turn();
        Ok(())
    }

    /// Back to the lobby with the same people, after a match.
    pub fn again(&mut self, conn: u64) {
        if self.phase != Phase::Finished || !self.is_host(conn) {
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
        let seats: Vec<Value> = self
            .seats
            .iter()
            .map(|s| json!({"name": s.name, "bot": s.human().is_none(), "doctrine": s.doctrine}))
            .collect();
        self.send(
            seat,
            &json!({"t": "begin", "config": self.config, "seats": seats, "you": seat,
            "history": self.history}),
        );
    }

    fn send_turn(&self, seat: usize, locked: bool) {
        let left = match self.phase {
            Phase::Programming { deadline: Some(d) } => d.saturating_duration_since(Instant::now()).as_secs() as i64,
            _ => -1,
        };
        self.send(
            seat,
            &json!({"t": "turn", "turn": self.turn, "hand_seed": self.hand_seeds[seat], "left": left,
            "locked": locked}),
        );
    }

    fn next_turn(&mut self) {
        self.turn += 1;
        self.hand_seeds = self.seats.iter().map(|_| seed()).collect();
        let deadline = (self.config.clock > 0).then(|| Instant::now() + Duration::from_secs(self.config.clock.into()));
        self.phase = Phase::Programming { deadline };
        for i in 0..self.seats.len() {
            if let Some(h) = self.seats[i].human_mut() {
                h.orders = None;
                h.done = None;
            }
            self.send_turn(i, false);
        }
        self.tell_room();
    }

    pub fn orders(&mut self, conn: u64, turn: u32, orders: &Value) {
        let Some(seat) = self.seat_of(conn) else {
            return;
        };
        if !matches!(self.phase, Phase::Programming { .. }) || turn != self.turn {
            return;
        }
        let h = self.seats[seat].human_mut().unwrap();
        // Null takes the orders back, as long as the turn hasn't been revealed.
        h.orders = (!orders.is_null()).then(|| tidy_orders(orders));
        self.tell_room();
        self.advance();
    }

    pub fn done(&mut self, conn: u64, turn: u32, hash: String, over: bool, winner: i64) {
        let Some(seat) = self.seat_of(conn) else {
            return;
        };
        if !matches!(self.phase, Phase::Playback { .. }) || turn != self.turn || hash.len() > 64 {
            return;
        }
        self.seats[seat].human_mut().unwrap().done = Some(Report { hash, over, winner });
        self.advance();
    }

    /// Move on if nobody is left to wait for. Called after every change and on a timer.
    pub fn advance(&mut self) {
        if !self.anyone_here() {
            return; // everyone dropped: hold the match where it is
        }
        let waited_for = |h: &&Human| h.tx.is_some() || h.dropped.is_some_and(|d| d.elapsed() < GRACE);
        let here = || self.seats.iter().filter_map(Seat::human).filter(waited_for);
        match self.phase {
            Phase::Programming { deadline } => {
                if here().all(|h| h.orders.is_some()) || deadline.is_some_and(|d| Instant::now() > d) {
                    self.reveal();
                }
            }
            Phase::Playback { since } if (here().all(|h| h.done.is_some()) || since.elapsed() > PLAYBACK_LIMIT) => {
                self.settle();
            }
            _ => {}
        }
    }

    fn reveal(&mut self) {
        // Null orders mean the squad's doctrine decides: bots, and players who ran out of time.
        let orders: Vec<Value> =
            self.seats.iter().map(|s| s.human().and_then(|h| h.orders.clone()).unwrap_or(Value::Null)).collect();
        let turn = json!({"turn": self.turn, "seed": seed(), "hand_seeds": self.hand_seeds, "orders": orders});
        self.history.push(turn.clone());
        self.phase = Phase::Playback { since: Instant::now() };
        let mut msg = turn;
        msg["t"] = "reveal".into();
        self.send_all(&msg);
    }

    fn settle(&mut self) {
        let reports: Vec<Report> = self.seats.iter().filter_map(Seat::human).filter_map(|h| h.done.clone()).collect();
        let votes = |r: &Report| reports.iter().filter(|q| *q == r).count();
        let Some(agreed) = reports.iter().max_by_key(|r| votes(r)).cloned() else {
            return self.next_turn(); // nobody reported in time
        };
        if votes(&agreed) != reports.len() {
            eprintln!("room {}: clients disagree about turn {}", self.code, self.turn);
            self.send_all(&json!({"t": "desync", "turn": self.turn}));
        }
        if agreed.over {
            self.phase = Phase::Finished;
            self.send_all(&json!({"t": "finished", "winner": agreed.winner}));
            self.tell_room();
        } else {
            self.next_turn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{Receiver, channel};

    fn config(clock: u16) -> Config {
        Config { map: 0, mode: 0, turns: 12, clock, public: true }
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
        r.join(1, "Ann", false, Value::Null, a).unwrap();
        r.join(2, "Bob", false, Value::Null, b).unwrap();
        (r, ra, rb)
    }

    #[test]
    fn orders_stay_secret_until_everyone_is_in() {
        let (mut r, mut a, mut b) = two();
        r.start(1).unwrap();
        let hand_a = last(&read(&mut a), "turn").unwrap()["hand_seed"].clone();
        let hand_b = last(&read(&mut b), "turn").unwrap()["hand_seed"].clone();
        r.orders(1, 1, &json!([[{"c": 3.0}, {"a": "lob", "x": 1, "y": 2, "evil": "x"}, {"a": "nuke"}]]));
        let seen = read(&mut b);
        assert!(last(&seen, "reveal").is_none());
        let text = serde_json::to_string(&seen).unwrap();
        assert!(!text.contains("\"lob\"") && !text.contains(&hand_a.to_string()));
        r.orders(2, 1, &json!([]));
        let seen = read(&mut b);
        let rev = last(&seen, "reveal").unwrap();
        assert_eq!(rev["orders"][0][0], json!([{"c": 3}, {"a": "lob", "x": 1, "y": 2}, null, null, null]));
        assert_eq!(rev["hand_seeds"], json!([hand_a, hand_b]));
    }

    #[test]
    fn next_turn_waits_for_playback_and_match_ends() {
        let (mut r, _a, mut b) = two();
        r.start(1).unwrap();
        for c in [1, 2] {
            r.orders(c, 1, &json!([]));
        }
        r.done(1, 1, "h".into(), false, -1);
        assert_eq!(r.turn, 1);
        r.done(2, 1, "h".into(), false, -1);
        assert_eq!(r.turn, 2);
        for c in [1, 2] {
            r.orders(c, 2, &json!([]));
        }
        r.done(1, 2, "h".into(), true, 1);
        r.done(2, 2, "other".into(), true, 1);
        let seen = read(&mut b);
        assert!(last(&seen, "desync").is_some());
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
        r.orders(1, 1, &json!([]));
        assert!(last(&read(&mut a), "reveal").is_none(), "gives a dropped player a moment");
        r.seats[1].human_mut().unwrap().dropped = Some(Instant::now() - GRACE);
        r.advance();
        assert!(last(&read(&mut a), "reveal").unwrap()["orders"][1].is_null());
        r.done(1, 1, "h".into(), false, -1);
        let (tx, mut back) = channel(64);
        assert!(r.rejoin(3, "wrong", tx.clone()).is_err());
        r.rejoin(3, &token, tx).unwrap();
        let seen = read(&mut back);
        assert_eq!(last(&seen, "begin").unwrap()["history"].as_array().unwrap().len(), 1);
        assert_eq!(last(&seen, "turn").unwrap()["turn"], 2);
        r.orders(1, 2, &json!([]));
        assert!(last(&read(&mut a), "reveal").is_none(), "waits for the returned player");
    }

    #[test]
    fn clock_runs_out() {
        let (mut r, mut a, _b) = two();
        r.start(1).unwrap();
        r.phase = Phase::Programming { deadline: Some(Instant::now() - Duration::from_secs(1)) };
        r.advance();
        assert_eq!(last(&read(&mut a), "reveal").unwrap()["orders"], json!([null, null]));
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
        r.join(1, "\u{7}  ", false, Value::Null, a).unwrap();
        assert_eq!(r.seats[0].name, "Player");
        assert!(r.start(1).is_err());
    }
}
