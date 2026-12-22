//! Usernames and passwords, in one SQLite file.
//!
//! Passwords are kept as Argon2id hashes. Signing in gives out a random token, and only its SHA-256
//! is stored, so a copy of the database can't be used to sign in as anyone.

use crate::ladder;
use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use rand::RngCore;
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::Path,
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const SESSION_DAYS: i64 = 180;
const KEY_PREFIX: &str = "rally_";
const MAX_KEYS: i64 = 10;
/// How many ranked matches can be watched again. Each takes about 100 KB.
const REPLAYS: i64 = 500;
const RESERVED: &[&str] = &["player", "guest", "admin", "server", "bot", "unnamed"];

/// What went wrong, in words for the player.
#[derive(Debug, PartialEq)]
pub enum Refused {
    Invalid(&'static str),
    Taken,
    WrongPassword,
    Broken,
}

impl From<rusqlite::Error> for Refused {
    fn from(e: rusqlite::Error) -> Self {
        eprintln!("accounts database: {e}");
        Refused::Broken
    }
}

/// Whoever a token or key belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    pub account: i64,
    pub name: String,
    /// They used an API key.
    pub program: bool,
}

#[derive(serde::Serialize)]
pub struct Key {
    pub id: i64,
    pub label: String,
    /// The first few characters, to tell keys apart.
    pub starts: String,
    pub created: i64,
    pub last_used: Option<i64>,
}

#[derive(serde::Serialize)]
pub struct Rank {
    pub name: String,
    pub rating: i64,
    pub wins: i64,
    pub losses: i64,
    pub draws: i64,
}

pub struct Accounts {
    db: Mutex<Connection>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

fn hash_password(password: &str) -> String {
    Argon2::default().hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng)).unwrap().to_string()
}

fn matches(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

pub struct RankedMatch {
    pub program: bool,
    pub players: [i64; 2],
    pub map: u8,
    pub mode: u8,
    /// Which of the two won, or none for a draw.
    pub winner: Option<usize>,
    pub replay: Value,
}

/// Rating and games played.
fn rating(db: &Connection, account: i64, program: bool) -> rusqlite::Result<(i64, i64)> {
    let sql = "SELECT rating, wins + losses + draws FROM ratings WHERE account = ? AND program = ?";
    let found = db.query_row(sql, params![account, program], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(found.unwrap_or((ladder::START, 0)))
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn check_password(password: &str) -> Result<(), Refused> {
    match password.len() {
        0..8 => Err(Refused::Invalid("Use a password of at least 8 characters.")),
        8..=200 => Ok(()),
        _ => Err(Refused::Invalid("That password is too long.")),
    }
}

impl Accounts {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    fn prepare(db: Connection) -> rusqlite::Result<Self> {
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS accounts (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 password TEXT NOT NULL,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 token BLOB PRIMARY KEY,
                 account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                 expires INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS api_keys (
                 id INTEGER PRIMARY KEY,
                 key BLOB NOT NULL UNIQUE,
                 account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                 label TEXT NOT NULL,
                 starts TEXT NOT NULL,
                 created INTEGER NOT NULL,
                 last_used INTEGER
             );
             CREATE TABLE IF NOT EXISTS ratings (
                 account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                 program INTEGER NOT NULL,
                 rating INTEGER NOT NULL,
                 wins INTEGER NOT NULL DEFAULT 0,
                 losses INTEGER NOT NULL DEFAULT 0,
                 draws INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (account, program)
             );
             -- Every ranked match, so ratings can be worked out again if somebody finds a way to cheat.
             CREATE TABLE IF NOT EXISTS ranked_matches (
                 id INTEGER PRIMARY KEY,
                 ended INTEGER NOT NULL,
                 program INTEGER NOT NULL,
                 map INTEGER NOT NULL,
                 mode INTEGER NOT NULL,
                 first INTEGER NOT NULL,
                 second INTEGER NOT NULL,
                 winner INTEGER
             );
             CREATE TABLE IF NOT EXISTS replays (match INTEGER PRIMARY KEY, replay TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS hosted_bots (
                 account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
                 -- The one that plays.
                 version INTEGER NOT NULL,
                 ranked INTEGER NOT NULL DEFAULT 0,
                 problem TEXT
             );
             CREATE TABLE IF NOT EXISTS bot_versions (
                 account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                 version INTEGER NOT NULL,
                 code TEXT NOT NULL,
                 note TEXT NOT NULL,
                 created INTEGER NOT NULL,
                 wins INTEGER NOT NULL DEFAULT 0,
                 losses INTEGER NOT NULL DEFAULT 0,
                 draws INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (account, version)
             );",
        )?;
        Ok(Accounts { db: Mutex::new(db) })
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::prepare(Connection::open_in_memory().unwrap()).unwrap()
    }

    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Slow on purpose, because of the password hash. Call it off the async threads.
    pub fn sign_up(&self, name: &str, password: &str) -> Result<(String, String), Refused> {
        if !(3..=16).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(Refused::Invalid("Use 3 to 16 letters, numbers, - or _ for your username."));
        }
        if RESERVED.contains(&name.to_lowercase().as_str()) {
            return Err(Refused::Taken);
        }
        check_password(password)?;
        let hash = hash_password(password);
        let db = self.db();
        match db.execute("INSERT INTO accounts (name, password, created) VALUES (?, ?, ?)", params![name, hash, now()])
        {
            Err(e) if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
                return Err(Refused::Taken);
            }
            other => other?,
        };
        let id = db.last_insert_rowid();
        Ok((name.to_string(), Self::new_session(&db, id)?))
    }

    /// Slow on purpose, like `sign_up`. Returns the name as it was registered, and a token.
    pub fn sign_in(&self, name: &str, password: &str) -> Result<(String, String), Refused> {
        // Unknown names are checked against this, so they take as long to refuse as a wrong password.
        static NOBODY: LazyLock<String> = LazyLock::new(|| hash_password("nobody has this one"));
        let found: Option<(i64, String, String)> = self
            .db()
            .query_row("SELECT id, name, password FROM accounts WHERE name = ?", [name], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let ok = password.len() <= 200 && matches(password, found.as_ref().map_or(&*NOBODY, |f| &f.2));
        match found {
            Some((id, name, _)) if ok => Ok((name, Self::new_session(&self.db(), id)?)),
            _ => Err(Refused::WrongPassword),
        }
    }

    fn new_session(db: &Connection, account: i64) -> Result<String, Refused> {
        let token = random_token();
        db.execute("DELETE FROM sessions WHERE expires < ?", [now()])?;
        db.execute(
            "INSERT INTO sessions (token, account, expires) VALUES (?, ?, ?)",
            params![digest(&token), account, now() + SESSION_DAYS * 86400],
        )?;
        Ok(token)
    }

    /// Whose session token or API key this is, if it's still good.
    pub fn who(&self, token: &str) -> Option<Identity> {
        let db = self.db();
        let program = token.starts_with(KEY_PREFIX);
        let sql = if program {
            "UPDATE api_keys SET last_used = ?2 WHERE key = ?1 RETURNING account, (SELECT name FROM accounts WHERE id = account)"
        } else {
            "SELECT account, name FROM sessions JOIN accounts ON accounts.id = account WHERE token = ?1 AND expires > ?2"
        };
        db.query_row(sql, params![digest(token), now()], |r| {
            Ok(Identity { account: r.get(0)?, name: r.get(1)?, program })
        })
        .ok()
    }

    /// The key itself is returned this once and can't be looked up again.
    pub fn new_key(&self, account: i64, label: &str) -> Result<(Key, String), Refused> {
        let label: String = label.trim().chars().filter(|c| !c.is_control()).take(40).collect();
        if label.is_empty() {
            return Err(Refused::Invalid("Give the key a label, so you know which program uses it."));
        }
        let db = self.db();
        let have: i64 = db.query_row("SELECT count(*) FROM api_keys WHERE account = ?", [account], |r| r.get(0))?;
        if have >= MAX_KEYS {
            return Err(Refused::Invalid("You have 10 keys already. Delete one first."));
        }
        let key = format!("{KEY_PREFIX}{}", random_token());
        let (starts, created) = (key[..KEY_PREFIX.len() + 4].to_string(), now());
        db.execute(
            "INSERT INTO api_keys (key, account, label, starts, created) VALUES (?, ?, ?, ?, ?)",
            params![digest(&key), account, label, starts, created],
        )?;
        Ok((Key { id: db.last_insert_rowid(), label, starts, created, last_used: None }, key))
    }

    pub fn keys(&self, account: i64) -> Result<Vec<Key>, Refused> {
        let db = self.db();
        let mut q =
            db.prepare("SELECT id, label, starts, created, last_used FROM api_keys WHERE account = ? ORDER BY id")?;
        let rows = q.query_map([account], |r| {
            Ok(Key { id: r.get(0)?, label: r.get(1)?, starts: r.get(2)?, created: r.get(3)?, last_used: r.get(4)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_key(&self, account: i64, id: i64) -> Result<bool, Refused> {
        Ok(self.db().execute("DELETE FROM api_keys WHERE id = ? AND account = ?", [id, account])? == 1)
    }

    // --- Ratings ---

    pub fn rating(&self, account: i64, program: bool) -> i64 {
        rating(&self.db(), account, program).map_or(ladder::START, |r| r.0)
    }

    /// Takes in the result of a ranked match. Returns its number, and each player's rating before and
    /// after.
    pub fn record(&self, m: &RankedMatch) -> rusqlite::Result<(i64, [(i64, i64); 2])> {
        let mut db = self.db();
        let db = db.transaction()?;
        let old = [rating(&db, m.players[0], m.program)?, rating(&db, m.players[1], m.program)?];
        let mut out = [(0, 0); 2];
        for (i, &(mine, games)) in old.iter().enumerate() {
            let result = m.winner.map_or(0.5, |w| if w == i { 1.0 } else { 0.0 });
            let new = ladder::new_rating(mine, old[1 - i].0, result, games);
            db.execute(
                "INSERT INTO ratings (account, program, rating, wins, losses, draws) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT DO UPDATE SET rating = ?3, wins = wins + ?4, losses = losses + ?5, draws = draws + ?6",
                params![m.players[i], m.program, new, result == 1.0, result == 0.0, result == 0.5],
            )?;
            out[i] = (mine, new);
        }
        db.execute(
            "INSERT INTO ranked_matches (ended, program, map, mode, first, second, winner) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![now(), m.program, m.map, m.mode, m.players[0], m.players[1], m.winner.map(|w| m.players[w])],
        )?;
        let id = db.last_insert_rowid();
        db.execute("INSERT INTO replays (match, replay) VALUES (?, ?)", params![id, m.replay.to_string()])?;
        db.execute("DELETE FROM replays WHERE match <= ?", [id - REPLAYS])?;
        db.commit()?;
        Ok((id, out))
    }

    /// The latest ranked matches, newest first: everybody's, or one player's.
    pub fn matches(&self, program: bool, player: Option<&str>) -> Result<Vec<Value>, Refused> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT m.id, ended, map, mode, a.name, b.name, winner = first, winner = second
             FROM ranked_matches m JOIN accounts a ON a.id = first JOIN accounts b ON b.id = second
             WHERE program = ?1 AND (?2 IS NULL OR a.name = ?2 OR b.name = ?2) ORDER BY m.id DESC LIMIT 20",
        )?;
        let rows = q.query_map(params![program, player], |r| {
            let (first, second): (Option<bool>, Option<bool>) = (r.get(6)?, r.get(7)?);
            let winner = if first == Some(true) {
                0
            } else if second == Some(true) {
                1
            } else {
                -1
            };
            Ok(json!({"id": r.get::<_, i64>(0)?, "ended": r.get::<_, i64>(1)?, "map": r.get::<_, i64>(2)?,
                "mode": r.get::<_, i64>(3)?, "players": [r.get::<_, String>(4)?, r.get::<_, String>(5)?],
                "winner": winner}))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn replay(&self, id: i64) -> Option<String> {
        self.db().query_row("SELECT replay FROM replays WHERE match = ?", [id], |r| r.get(0)).ok()
    }

    /// The best 100, best first.
    pub fn ladder(&self, program: bool) -> Result<Vec<Rank>, Refused> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT name, rating, wins, losses, draws FROM ratings JOIN accounts ON accounts.id = account
             WHERE program = ? ORDER BY rating DESC, wins DESC, name LIMIT 100",
        )?;
        let rows = q.query_map([program], |r| {
            Ok(Rank { name: r.get(0)?, rating: r.get(1)?, wins: r.get(2)?, losses: r.get(3)?, draws: r.get(4)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn sign_out(&self, token: &str) -> Result<(), Refused> {
        self.db().execute("DELETE FROM sessions WHERE token = ?", [digest(token)])?;
        Ok(())
    }

    pub fn is_taken(&self, name: &str) -> bool {
        self.db().query_row("SELECT 1 FROM accounts WHERE name = ?", [name], |_| Ok(())).is_ok()
    }

    /// For the person running the server: there's no email, so this is the only way back in.
    pub fn reset_password(&self, name: &str, password: &str) -> Result<bool, Refused> {
        check_password(password)?;
        let hash = hash_password(password);
        let db = self.db();
        let changed = db.execute("UPDATE accounts SET password = ? WHERE name = ?", [&hash, name])?;
        for table in ["sessions", "api_keys"] {
            db.execute(
                &format!("DELETE FROM {table} WHERE account = (SELECT id FROM accounts WHERE name = ?)"),
                [name],
            )?;
        }
        Ok(changed == 1)
    }
}

/// Counts tries per key, and says no once there have been too many in the window.
pub struct Limiter {
    most: u32,
    window: Duration,
    tries: Mutex<HashMap<String, (Instant, u32)>>,
}

impl Limiter {
    pub fn new(most: u32, window: Duration) -> Self {
        Limiter { most, window, tries: Mutex::default() }
    }

    pub fn allow(&self, key: &str) -> bool {
        let mut tries = self.tries.lock().unwrap_or_else(|e| e.into_inner());
        if tries.len() > 10_000 {
            tries.retain(|_, (since, _)| since.elapsed() < self.window);
        }
        let entry = tries.entry(key.to_string()).or_insert((Instant::now(), 0));
        if entry.0.elapsed() >= self.window {
            *entry = (Instant::now(), 0);
        }
        entry.1 += 1;
        entry.1 <= self.most
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Accounts {
        Accounts::in_memory()
    }

    #[test]
    fn sign_up_in_and_out() {
        let a = fresh();
        let (name, token) = a.sign_up("Ann_1", "correct horse").unwrap();
        assert_eq!((name.as_str(), a.who(&token).map(|w| w.name).as_deref()), ("Ann_1", Some("Ann_1")));
        assert_eq!(a.sign_up("ann_1", "another password"), Err(Refused::Taken), "case doesn't make a new name");
        assert_eq!(a.sign_in("Ann_1", "wrong horse"), Err(Refused::WrongPassword));
        assert_eq!(a.sign_in("Nobody", "nobody has this one"), Err(Refused::WrongPassword));
        let (name, second) = a.sign_in("ANN_1", "correct horse").unwrap();
        assert_eq!(name, "Ann_1");
        a.sign_out(&token).unwrap();
        assert!(a.who(&token).is_none() && a.who(&second).is_some());
        assert!(a.is_taken("aNN_1") && !a.is_taken("Bob"));
    }

    #[test]
    fn nothing_usable_is_stored() {
        let a = fresh();
        let (_, token) = a.sign_up("Ann", "correct horse").unwrap();
        let db = a.db();
        let hash: String = db.query_row("SELECT password FROM accounts", [], |r| r.get(0)).unwrap();
        let stored: Vec<u8> = db.query_row("SELECT token FROM sessions", [], |r| r.get(0)).unwrap();
        assert!(hash.starts_with("$argon2id$") && !hash.contains("correct"));
        assert_ne!(stored, token.as_bytes());
    }

    #[test]
    fn bad_names_and_passwords() {
        let a = fresh();
        for name in ["ab", "seventeen_letters", "sp ace", "Zoë", "", "a\nb"] {
            assert!(matches!(a.sign_up(name, "correct horse"), Err(Refused::Invalid(_))), "{name}");
        }
        assert_eq!(a.sign_up("Guest", "correct horse"), Err(Refused::Taken));
        assert!(matches!(a.sign_up("Ann", "short"), Err(Refused::Invalid(_))));
    }

    #[test]
    fn reset_signs_everyone_out() {
        let a = fresh();
        let (_, token) = a.sign_up("Ann", "correct horse").unwrap();
        assert!(a.reset_password("ann", "battery staple").unwrap());
        assert!(a.who(&token).is_none());
        assert!(a.sign_in("Ann", "correct horse").is_err() && a.sign_in("Ann", "battery staple").is_ok());
        assert!(!a.reset_password("Bob", "battery staple").unwrap());
    }

    #[test]
    fn expired_sessions_stop_working() {
        let a = fresh();
        let (_, token) = a.sign_up("Ann", "correct horse").unwrap();
        a.db().execute("UPDATE sessions SET expires = ?", [now() - 1]).unwrap();
        assert!(a.who(&token).is_none());
    }

    #[test]
    fn limiter() {
        let l = Limiter::new(2, Duration::from_millis(30));
        assert!(l.allow("a") && l.allow("a") && !l.allow("a") && l.allow("b"));
        std::thread::sleep(Duration::from_millis(40));
        assert!(l.allow("a"));
    }

    #[test]
    fn api_keys() {
        let a = fresh();
        let (_, session) = a.sign_up("Ann", "correct horse").unwrap();
        let ann = a.who(&session).unwrap();
        assert!(!ann.program);
        let (key, secret) = a.new_key(ann.account, " My bot ").unwrap();
        assert!(secret.starts_with(&key.starts) && secret.len() == 70 && key.label == "My bot");
        assert_eq!(a.who(&secret), Some(Identity { program: true, ..ann.clone() }));
        assert!(a.keys(ann.account).unwrap()[0].last_used.is_some());
        let (_, other) = a.sign_up("Bob", "correct horse").unwrap();
        let bob = a.who(&other).unwrap();
        assert!(!a.delete_key(bob.account, key.id).unwrap(), "not Bob's to delete");
        assert!(a.delete_key(ann.account, key.id).unwrap() && a.who(&secret).is_none());
        assert!(a.new_key(ann.account, " ").is_err());
        for i in 0..MAX_KEYS {
            a.new_key(ann.account, &i.to_string()).unwrap();
        }
        assert!(a.new_key(ann.account, "one more").is_err());
        a.reset_password("Ann", "battery staple").unwrap();
        assert!(a.keys(ann.account).unwrap().is_empty());
    }

    #[test]
    fn ratings() {
        let a = fresh();
        let id = |name: &str| a.who(&a.sign_up(name, "correct horse").unwrap().1).unwrap().account;
        let players = [id("Ann"), id("Bob")];
        let m =
            |winner, program| RankedMatch { program, players, map: 0, mode: 0, winner, replay: json!({"turns": []}) };
        assert_eq!(a.record(&m(Some(1), true)).unwrap(), (1, [(1200, 1180), (1200, 1220)]));
        a.record(&m(None, true)).unwrap();
        let list = a.matches(true, Some("bob")).unwrap();
        assert_eq!((list.len(), &list[0]["winner"], &list[1]["winner"]), (2, &json!(-1), &json!(1)));
        assert!(a.matches(true, Some("Cat")).unwrap().is_empty() && a.replay(1).is_some() && a.replay(3).is_none());
        let top = &a.ladder(true).unwrap();
        assert_eq!((&*top[0].name, top[0].wins, top[0].draws, top[1].losses), ("Bob", 1, 1, 1));
        assert!(top[0].rating < 1220 && a.rating(players[1], true) == top[0].rating);
        assert!(a.ladder(false).unwrap().is_empty() && a.rating(players[1], false) == 1200, "people have their own");
    }
}
