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
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        db.execute("DELETE FROM sessions WHERE expires < ?", [now()])?;
        db.execute(
            "INSERT INTO sessions (token, account, expires) VALUES (?, ?, ?)",
            params![digest(&token), account, now() + SESSION_DAYS * 86400],
        )?;
        Ok(token)
    }

    /// Whose token this is, if it's still good.
    pub fn who(&self, token: &str) -> Option<String> {
        self.db()
            .query_row(
                "SELECT name FROM sessions JOIN accounts ON accounts.id = account WHERE token = ? AND expires > ?",
                params![digest(token), now()],
                |r| r.get(0),
            )
            .ok()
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
        db.execute("DELETE FROM sessions WHERE account = (SELECT id FROM accounts WHERE name = ?)", [name])?;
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
        assert_eq!((name.as_str(), a.who(&token).as_deref()), ("Ann_1", Some("Ann_1")));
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
}
