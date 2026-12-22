//! Usernames and passwords, in one SQLite file.
//!
//! Passwords are kept as Argon2id hashes. Signing in gives out a random token, and only its SHA-256
//! is stored, so a copy of the database can't be used to sign in as anyone.

use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use rand::RngCore;
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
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

pub struct Accounts {
    db: Mutex<Connection>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

fn hash_password(password: &str) -> String {
    Argon2::default().hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng)).unwrap().to_string()
}

fn matches(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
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
             );",
        )?;
        Ok(Accounts { db: Mutex::new(db) })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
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
        Accounts::prepare(Connection::open_in_memory().unwrap()).unwrap()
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
}
