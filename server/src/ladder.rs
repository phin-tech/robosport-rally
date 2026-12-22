//! Ranked matches: who's waiting for one, who should meet whom, and what a result does to ratings.
//! People and programs have a ladder each. Opponents, boards and time limits are never the
//! players' choice, so nobody can arrange an easy match.

use crate::{accounts::Identity, room::Config};
use rand::Rng;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::Sender;

pub const START: i64 = 1200;
/// Everyone waits at least this long, so there's some choice of opponent, and so two programs
/// can't play each other flat out all day.
const SHORTEST_WAIT: Duration = Duration::from_secs(2);
const WAITING_PER_ACCOUNT: usize = 5;

pub fn name(program: bool) -> &'static str {
    if program { "bots" } else { "people" }
}

/// Elo. `result` is 1 for a win, 0.5 for a draw. New players move faster, to find their level.
pub fn new_rating(mine: i64, theirs: i64, result: f64, games: i64) -> i64 {
    let expected = 1.0 / (1.0 + 10f64.powf((theirs - mine) as f64 / 400.0));
    let step = if games < 20 { 40.0 } else { 20.0 };
    mine + (step * (result - expected)).round() as i64
}

/// Every ranked match is like this, on a board and mode picked at random.
pub fn settings(program: bool) -> Config {
    let mut rng = rand::rng();
    Config {
        map: rng.random_range(0..3),
        mode: rng.random_range(0..3),
        turns: 12,
        clock: if program { 5 } else { 45 },
        bank: 0,
        public: false,
    }
}

pub struct Waiting {
    pub conn: u64,
    pub who: Identity,
    pub rating: i64,
    pub doctrine: Value,
    pub tx: Sender<String>,
    pub since: Instant,
}

#[derive(Default)]
pub struct Queue {
    waiting: Vec<Waiting>,
    /// Rooms found for connections that haven't heard yet.
    pub found: HashMap<u64, String>,
}

impl Queue {
    pub fn add(&mut self, w: Waiting) -> Result<(), &'static str> {
        self.remove(w.conn);
        if self.waiting.iter().filter(|q| q.who.account == w.who.account).count() >= WAITING_PER_ACCOUNT {
            return Err("Your account is already waiting for 5 matches.");
        }
        self.waiting.push(w);
        Ok(())
    }

    pub fn remove(&mut self, conn: u64) {
        self.waiting.retain(|w| w.conn != conn);
    }

    /// Whoever has waited longest meets the closest rating on their ladder, but never themselves.
    pub fn pair(&mut self) -> Option<[Waiting; 2]> {
        let ready = |w: &Waiting| w.since.elapsed() >= SHORTEST_WAIT;
        for (i, a) in self.waiting.iter().enumerate().filter(|(_, w)| ready(w)) {
            let rivals = self.waiting.iter().enumerate().skip(i + 1);
            let fits = |b: &Waiting| ready(b) && b.who.program == a.who.program && b.who.account != a.who.account;
            let best = rivals.filter(|(_, b)| fits(b)).min_by_key(|(_, b)| (b.rating - a.rating).abs());
            if let Some((j, _)) = best {
                let b = self.waiting.remove(j); // j is after i, so take it out first
                return Some([self.waiting.remove(i), b]);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_move_the_right_way() {
        assert_eq!((new_rating(1200, 1200, 1.0, 0), new_rating(1200, 1200, 0.0, 0)), (1220, 1180));
        assert_eq!(new_rating(1200, 1200, 0.5, 0), 1200);
        assert_eq!(new_rating(1200, 1200, 1.0, 20), 1210);
        assert!(new_rating(1200, 1600, 1.0, 0) > 1230, "an upset counts for more");
        assert!(new_rating(1600, 1200, 1.0, 0) < 1605);
    }

    #[test]
    fn pairs_the_closest_rating_on_the_same_ladder() {
        let mut q = Queue::default();
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        let long_ago = Instant::now() - SHORTEST_WAIT;
        let mut add = |conn, account, program, rating, since| {
            let who = Identity { account, name: String::new(), program };
            q.add(Waiting { conn, who, rating, doctrine: Value::Null, tx: tx.clone(), since })
        };
        add(1, 1, true, 1200, long_ago).unwrap();
        add(2, 1, true, 1200, long_ago).unwrap(); // the same account
        add(3, 2, false, 1200, long_ago).unwrap(); // a person
        add(4, 3, true, 1500, long_ago).unwrap();
        add(5, 4, true, 1250, long_ago).unwrap();
        add(6, 5, true, 1200, Instant::now()).unwrap(); // only just arrived
        for conn in 10..14 {
            add(conn, 2, false, 1200, long_ago).unwrap();
        }
        assert!(add(14, 2, false, 1200, long_ago).is_err(), "too many at once");
        let mut pairs = vec![];
        while let Some([a, b]) = q.pair() {
            pairs.push((a.conn, b.conn));
        }
        assert_eq!(pairs, [(1, 5), (2, 4)]);
    }
}
