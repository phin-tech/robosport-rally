//! Bots the server runs itself: Python an account has submitted, played in the sandbox (`sandbox/`).
//!
//! In a match, a hosted bot is a client like any other. It has a connection number, gets the same
//! messages and sends the same ones back, so nothing in the rooms or the queue knows about it.

use crate::{
    FromClient, Hall, Reply, TOO_MANY, accounts,
    accounts::{Accounts, Identity, Limiter, Refused},
    caller_is, gone, handle, no,
    places::{Place, Places},
    planner, room,
    sim::{self, Sim},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use rand::{Rng, SeedableRng, rngs::StdRng};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::{
        TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::{Semaphore, mpsc},
    time::timeout,
};

/// Together these leave no more bots running than the sandbox has places for, which is 10:
/// a test can take two.
const RANKED_AT_ONCE: usize = 4;
const TESTS_AT_ONCE: usize = 2;
const VISITS_AT_ONCE: usize = 2;
const MAX_CODE: usize = 64 * 1024;
const MAX_VERSIONS: i64 = 50;
const MAX_MATCHES: usize = 20;
/// A test that has taken this long finishes the match it's on and stops there.
const LONG_TEST: Duration = Duration::from_secs(20);
const MODES: [&str; 3] = ["rally", "salvage", "survival"];

pub struct Hosted {
    places: Places,
    /// Between a bot's ranked matches, so a few bots can't keep the machine busy all day.
    rest: Duration,
    ranked: Mutex<HashMap<i64, Doing>>,
    tests: Semaphore,
    visits: Arc<Semaphore>,
    tries: Limiter,
}

#[derive(PartialEq)]
enum Doing {
    Playing,
    Resting(Instant),
}

impl Hosted {
    pub fn from_env() -> Self {
        let rest = std::env::var("RALLY_BOT_REST").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
        Hosted {
            places: Places::from_env(),
            rest: Duration::from_secs(rest),
            ranked: Mutex::default(),
            tests: Semaphore::new(TESTS_AT_ONCE),
            visits: Arc::new(Semaphore::new(VISITS_AT_ONCE)),
            tries: Limiter::new(60, Duration::from_secs(900)),
        }
    }

    fn runs_bots(&self) -> bool {
        !matches!(self.places, Places::None)
    }

    fn ranked(&self) -> MutexGuard<'_, HashMap<i64, Doing>> {
        self.ranked.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// --- Keeping them ---

struct Bot {
    code: String,
    version: i64,
    ranked: bool,
    problem: Option<String>,
}

impl Accounts {
    /// The version that plays.
    fn bot(&self, account: i64) -> Result<Option<Bot>, Refused> {
        let sql = "SELECT code, version, ranked, problem FROM hosted_bots JOIN bot_versions USING (account, version)
                   WHERE account = ?";
        let row =
            |r: &rusqlite::Row| Ok(Bot { code: r.get(0)?, version: r.get(1)?, ranked: r.get(2)?, problem: r.get(3)? });
        Ok(self.db().query_row(sql, [account], row).optional()?)
    }

    fn versions(&self, account: i64) -> Result<Vec<Value>, Refused> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT version, note, created, wins, losses, draws FROM bot_versions WHERE account = ?
             ORDER BY version DESC",
        )?;
        let rows = q.query_map([account], |r| {
            Ok(json!({"version": r.get::<_, i64>(0)?, "note": r.get::<_, String>(1)?, "created": r.get::<_, i64>(2)?,
                "wins": r.get::<_, i64>(3)?, "losses": r.get::<_, i64>(4)?, "draws": r.get::<_, i64>(5)?}))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn version_code(&self, account: i64, version: i64) -> Result<Option<String>, Refused> {
        let sql = "SELECT code FROM bot_versions WHERE account = ? AND version = ?";
        Ok(self.db().query_row(sql, [account, version], |r| r.get(0)).optional()?)
    }

    /// Somebody else's bot, if they've put it up for matches against others.
    fn rival(&self, name: &str) -> Result<Option<String>, Refused> {
        let sql = "SELECT code FROM hosted_bots JOIN bot_versions USING (account, version)
                   JOIN accounts ON accounts.id = account WHERE ranked AND name = ?";
        Ok(self.db().query_row(sql, [name], |r| r.get(0)).optional()?)
    }

    /// Keeps new code. It's the version that plays from now on, unless this is only for later.
    fn save_bot(&self, account: i64, code: &str, note: &str, play: bool) -> Result<i64, Refused> {
        let mut db = self.db();
        let db = db.transaction()?;
        let version: i64 =
            db.query_row("SELECT coalesce(max(version), 0) + 1 FROM bot_versions WHERE account = ?", [account], |r| {
                r.get(0)
            })?;
        db.execute(
            "INSERT INTO bot_versions (account, version, code, note, created) VALUES (?, ?, ?, ?, ?)",
            params![account, version, code, note, accounts::now()],
        )?;
        db.execute(
            "INSERT INTO hosted_bots (account, version) VALUES (?1, ?2) ON CONFLICT DO UPDATE
             SET version = iif(?3, ?2, version), problem = iif(?3, NULL, problem)",
            params![account, version, play],
        )?;
        db.execute(
            "DELETE FROM bot_versions WHERE account = ?1 AND version <= ?2
             AND version <> (SELECT version FROM hosted_bots WHERE account = ?1)",
            [account, version - MAX_VERSIONS],
        )?;
        db.commit()?;
        Ok(version)
    }

    fn use_version(&self, account: i64, version: i64) -> Result<bool, Refused> {
        let sql = "UPDATE hosted_bots SET version = ?2, problem = NULL WHERE account = ?1
                   AND EXISTS (SELECT 1 FROM bot_versions WHERE account = ?1 AND version = ?2)";
        Ok(self.db().execute(sql, [account, version])? == 1)
    }

    fn rank_bot(&self, account: i64, ranked: bool) -> Result<(), Refused> {
        self.db().execute("UPDATE hosted_bots SET ranked = ? WHERE account = ?", params![ranked, account])?;
        Ok(())
    }

    fn delete_bot(&self, account: i64) -> Result<bool, Refused> {
        let db = self.db();
        db.execute("DELETE FROM bot_versions WHERE account = ?", [account])?;
        Ok(db.execute("DELETE FROM hosted_bots WHERE account = ?", [account])? == 1)
    }

    fn count_match(&self, account: i64, version: i64, won: Option<bool>) {
        let _ = self.db().execute(
            "UPDATE bot_versions SET wins = wins + ?1, losses = losses + ?2, draws = draws + ?3
             WHERE account = ?4 AND version = ?5",
            params![won == Some(true), won == Some(false), won.is_none(), account, version],
        );
    }

    /// Notes what went wrong in the last match, if anything. Too much of it takes the bot out of the
    /// ranked queue. Says nothing about newer code than the code that played.
    fn after_match(&self, account: i64, version: i64, problem: Option<&str>, stop: bool) {
        let _ = self.db().execute(
            "UPDATE hosted_bots SET problem = ?1, ranked = ranked AND NOT ?2 WHERE account = ?3 AND version = ?4",
            params![problem, stop, account, version],
        );
    }

    fn ranked_bots(&self) -> rusqlite::Result<Vec<Identity>> {
        let db = self.db();
        let mut q =
            db.prepare("SELECT account, name FROM hosted_bots JOIN accounts ON accounts.id = account WHERE ranked")?;
        q.query_map([], |r| Ok(Identity { account: r.get(0)?, name: r.get(1)?, program: true }))?.collect()
    }
}

// --- The sandbox ---

struct Session {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
}

enum Trouble {
    /// The bot's own fault, in Python's words.
    Bot(String),
    /// Ours.
    Sandbox,
}

/// Runs a bot's code in the place it has, or gets it one.
async fn start(hall: &Hall, place: &mut Option<Place>, code: &str) -> Result<(Session, String), Trouble> {
    if place.is_none() {
        *place = hall.hosted.places.get().await;
    }
    let started = Session::open(place.as_ref().ok_or(Trouble::Sandbox)?, code).await;
    if matches!(started, Err(Trouble::Sandbox)) {
        *place = None;
    }
    started
}

impl Session {
    async fn open(place: &Place, code: &str) -> Result<(Self, String), Trouble> {
        let addr = &place.addr;
        let connect = async {
            loop {
                if let Ok(Ok(s)) = timeout(Duration::from_secs(1), TcpStream::connect(addr)).await {
                    return s;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let Ok(socket) = timeout(Duration::from_secs(5), connect).await else {
            eprintln!("the sandbox at {addr} isn't answering");
            return Err(Trouble::Sandbox);
        };
        let (read, write) = socket.into_split();
        let mut s = Session { lines: BufReader::new(read).lines(), write };
        let reply = s.ask(&json!({ "code": code })).await?;
        Ok((s, printed(&reply)))
    }

    async fn ask(&mut self, msg: &Value) -> Result<Value, Trouble> {
        let line = format!("{msg}\n");
        let reply = timeout(Duration::from_secs(10), async {
            self.write.write_all(line.as_bytes()).await.ok()?;
            serde_json::from_str::<Value>(&self.lines.next_line().await.ok()??).ok()
        });
        let reply = reply.await.ok().flatten().ok_or(Trouble::Sandbox)?;
        match reply["error"].as_str() {
            Some(_) if reply["ours"] == true => Err(Trouble::Sandbox),
            Some(e) => Err(Trouble::Bot(match printed(&reply) {
                p if p.is_empty() => e.to_string(),
                p => format!("{e}\nIt printed:\n{p}"),
            })),
            None => Ok(reply),
        }
    }
}

fn printed(reply: &Value) -> String {
    reply["printed"].as_str().unwrap_or_default().to_string()
}

/// What think() is called with, apart from what changes every turn.
fn game(map: usize, mode: usize, turns: u64, board: Value, you: usize) -> Value {
    json!({"map": map, "mode": MODES[mode], "turns": turns, "board": board, "you": you, "last": null})
}

// --- Playing ---

/// A hosted bot's seat at the server. Letting go of it is like losing a connection.
struct Client {
    hall: Arc<Hall>,
    conn: u64,
    code: Option<String>,
    who: Identity,
    tx: mpsc::Sender<String>,
    rx: mpsc::Receiver<String>,
}

impl Client {
    fn new(hall: Arc<Hall>, who: Identity) -> Self {
        let (tx, rx) = mpsc::channel(256);
        Client { conn: hall.new_conn(), hall, code: None, who, tx, rx }
    }

    fn send(&mut self, msg: FromClient) -> Result<(), &'static str> {
        handle(&self.hall, self.conn, &mut self.code, &mut Some(self.who.clone()), &self.tx, msg)
    }

    /// Plays until its match is over, or there's no point in waiting for one.
    async fn play(mut self, mut bot: Bot, ranked: bool) {
        let (mut place, mut session, mut broken) = (None, None, None);
        let (mut game_now, mut turns, mut failed, mut problem) = (Value::Null, 0, 0, None);
        let mut heard = Instant::now();
        let mut finished = false;
        loop {
            let msg: Value = match timeout(Duration::from_secs(5), self.rx.recv()).await {
                Ok(Some(text)) => serde_json::from_str(&text).unwrap_or_default(),
                Ok(None) => break,
                Err(_) => {
                    let changed = || {
                        let now = self.hall.accounts.bot(self.who.account).ok().flatten();
                        now.is_none_or(|b| !b.ranked)
                    };
                    let waiting = ranked && game_now.is_null();
                    if finished || (waiting && changed()) || (!waiting && heard.elapsed() > Duration::from_secs(900)) {
                        break;
                    }
                    continue;
                }
            };
            heard = Instant::now();
            match msg["t"].as_str().unwrap_or_default() {
                "begin" => {
                    let c = |k: &str| msg["config"][k].as_u64().unwrap_or(0);
                    let you = msg["you"].as_u64().unwrap_or(0) as usize;
                    // Not before: it could have been waiting for a long time, and have a new version by now.
                    if let Ok(Some(now)) = self.hall.accounts.bot(self.who.account) {
                        bot = now;
                    }
                    match start(&self.hall, &mut place, &bot.code).await {
                        Ok((s, _)) => session = Some(s),
                        Err(Trouble::Bot(e)) => broken = Some(format!("It wouldn't start. {e}")),
                        Err(Trouble::Sandbox) => {}
                    }
                    game_now = game(c("map") as usize, c("mode") as usize, c("turns"), msg["board"].clone(), you);
                }
                "turn" if msg["locked"] == false => {
                    turns += 1;
                    for k in ["turn", "hand", "state"] {
                        game_now[k] = msg[k].clone();
                    }
                    let turn = msg["turn"].as_u64().unwrap_or(0) as u32;
                    let answer = match (&broken, &mut session) {
                        (Some(e), _) => Err(Trouble::Bot(e.clone())),
                        (_, Some(s)) => s.ask(&json!({ "game": game_now })).await,
                        _ => Err(Trouble::Sandbox),
                    };
                    match answer {
                        Ok(r) => {
                            let _ = self.send(FromClient::Orders { turn, orders: r["orders"].clone() });
                        }
                        Err(Trouble::Bot(e)) => {
                            let _ = self.send(FromClient::Orders { turn, orders: "doctrine".into() });
                            failed += 1;
                            problem = Some(format!("Turn {turn}: {e}"));
                        }
                        Err(Trouble::Sandbox) => {
                            let _ = self.send(FromClient::Orders { turn, orders: "doctrine".into() });
                            place = None;
                            session = start(&self.hall, &mut place, &bot.code).await.ok().map(|(s, _)| s);
                        }
                    }
                }
                "reveal" => {
                    game_now["last"] = json!({"orders": msg["orders"], "hands": msg["hands"], "events": msg["events"]});
                }
                "finished" if !ranked => break,
                "finished" => {
                    let winner = msg["winner"].as_u64();
                    self.hall.accounts.count_match(
                        self.who.account,
                        bot.version,
                        winner.map(|w| Some(w) == game_now["you"].as_u64()),
                    );
                    finished = true;
                }
                "rated" => break,
                // Visiting somebody's room: don't sit there alone.
                "room" if !ranked && msg["lobby"] == true => {
                    let people = msg["seats"].as_array().into_iter().flatten();
                    if !people.into_iter().any(|s| s["online"] == true && s["program"] == false) {
                        break;
                    }
                }
                _ => {}
            }
        }
        if turns > 0 {
            let stop = ranked && failed * 2 >= turns;
            if stop {
                problem =
                    problem.map(|p| format!("Taken out of ranked play after failing {failed} of {turns} turns. {p}"));
            }
            self.hall.accounts.after_match(self.who.account, bot.version, problem.as_deref(), stop);
        }
        let _ = self.send(FromClient::Leave);
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        gone(&self.hall, self.conn, self.code.take());
    }
}

/// Keeps every ranked bot playing, a few at a time, whoever has waited longest first.
pub async fn keep_playing(hall: Arc<Hall>) {
    if !hall.hosted.runs_bots() {
        return;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tick.tick().await;
        let mut bots = hall.accounts.ranked_bots().unwrap_or_default();
        let mut doing = hall.hosted.ranked();
        doing.retain(|_, d| !matches!(d, Doing::Resting(since) if since.elapsed() > hall.hosted.rest * 10));
        let since = |d: Option<&Doing>| if let Some(Doing::Resting(t)) = d { Some(*t) } else { None };
        bots.retain(|b| match doing.get(&b.account) {
            None => true,
            d => since(d).is_some_and(|t| t.elapsed() >= hall.hosted.rest),
        });
        bots.sort_by_key(|b| since(doing.get(&b.account)));
        let playing = doing.values().filter(|d| **d == Doing::Playing).count();
        for who in bots.into_iter().take(RANKED_AT_ONCE.saturating_sub(playing)) {
            doing.insert(who.account, Doing::Playing);
            let hall = hall.clone();
            tokio::spawn(async move {
                let account = who.account;
                // In a task of its own, so that even a panic leads to the line below.
                let _ = tokio::spawn(ranked_match(hall.clone(), who)).await;
                hall.hosted.ranked().insert(account, Doing::Resting(Instant::now()));
            });
        }
    }
}

async fn ranked_match(hall: Arc<Hall>, who: Identity) {
    let Ok(Some(bot)) = hall.accounts.bot(who.account) else { return };
    let mut client = Client::new(hall, who);
    if client.send(FromClient::Queue { doctrine: Value::Null }).is_ok() {
        client.play(bot, true).await;
    }
}

// --- The API ---

pub fn routes() -> Router<Arc<Hall>> {
    Router::new()
        .route("/api/bot", get(show).put(submit).delete(remove))
        .route("/api/bot/versions/{version}", get(show_version))
        .route("/api/bot/test", post(test))
        .route("/api/bot/join", post(join))
        .layer(DefaultBodyLimit::max(MAX_CODE * 2 + 4096))
}

fn allowed(hall: &Hall, headers: &HeaderMap) -> Result<Identity, (StatusCode, Json<Value>)> {
    let who = caller_is(hall, headers)?;
    if !hall.hosted.runs_bots() {
        return Err(no(StatusCode::SERVICE_UNAVAILABLE, "This server doesn't run bots."));
    }
    if !hall.hosted.tries.allow(&who.account.to_string()) {
        return Err(no(StatusCode::TOO_MANY_REQUESTS, TOO_MANY));
    }
    Ok(who)
}

impl From<Trouble> for (StatusCode, Json<Value>) {
    fn from(t: Trouble) -> Self {
        match t {
            Trouble::Bot(e) => no(StatusCode::BAD_REQUEST, &e),
            Trouble::Sandbox => no(StatusCode::SERVICE_UNAVAILABLE, "Bots can't run right now. Try again soon."),
        }
    }
}

const NO_BOT: &str = "You haven't submitted a bot.";

async fn show(State(hall): State<Arc<Hall>>, headers: HeaderMap) -> Reply {
    let who = caller_is(&hall, &headers)?;
    let b = hall.accounts.bot(who.account)?.ok_or(no(StatusCode::NOT_FOUND, NO_BOT))?;
    Ok(Json(json!({"code": b.code, "version": b.version, "ranked": b.ranked, "problem": b.problem,
        "rating": hall.accounts.rating(who.account, true), "versions": hall.accounts.versions(who.account)?})))
}

const NO_VERSION: &str = "You have no version with that number.";

async fn show_version(State(hall): State<Arc<Hall>>, headers: HeaderMap, Path(version): Path<i64>) -> Reply {
    let who = caller_is(&hall, &headers)?;
    let code = hall.accounts.version_code(who.account, version)?.ok_or(no(StatusCode::NOT_FOUND, NO_VERSION))?;
    Ok(Json(json!({"version": version, "code": code})))
}

#[derive(Deserialize)]
struct Submission {
    code: Option<String>,
    #[serde(default)]
    note: String,
    /// Whether new code takes over from what plays now. It does unless told otherwise.
    play: Option<bool>,
    /// Go back, or forward, to a version from before.
    version: Option<i64>,
    ranked: Option<bool>,
}

async fn submit(State(hall): State<Arc<Hall>>, headers: HeaderMap, Json(s): Json<Submission>) -> Reply {
    let who = allowed(&hall, &headers)?;
    let mut saved = None;
    if let Some(code) = &s.code {
        if s.version.is_some() {
            return Err(no(StatusCode::BAD_REQUEST, "Send code or a version, not both. New code gets its own number."));
        }
        check(&hall, code).await?;
        let note: String = s.note.trim().chars().filter(|c| !c.is_control()).take(200).collect();
        saved = Some(hall.accounts.save_bot(who.account, code, &note, s.play.unwrap_or(true))?);
    } else if let Some(v) = s.version
        && !hall.accounts.use_version(who.account, v)?
    {
        return Err(no(StatusCode::NOT_FOUND, NO_VERSION));
    }
    if let Some(ranked) = s.ranked {
        hall.accounts.rank_bot(who.account, ranked)?;
    }
    let b = hall.accounts.bot(who.account)?.ok_or(no(StatusCode::NOT_FOUND, NO_BOT))?;
    Ok(Json(json!({"saved": saved, "version": b.version, "ranked": b.ranked})))
}

/// The first turn of each mode, to turn away code that can't even do that.
async fn check(hall: &Hall, code: &str) -> Result<(), (StatusCode, Json<Value>)> {
    too_long(code)?;
    let _place = hall.hosted.tests.acquire().await;
    let (mut session, _) = start(hall, &mut None, code).await?;
    for mode in 0..MODES.len() {
        let sim = Sim::new(mode, mode as u8, 2, 12);
        let mut g = game(mode, mode, 12, json!(sim.board()), 0);
        g["turn"] = 1.into();
        g["hand"] = room::hand_json(&sim::deal(rand::rng().random_range(1..0x7fff_ffff)));
        g["state"] = sim.state();
        session.ask(&json!({ "game": g })).await?;
    }
    Ok(())
}

fn too_long(code: &str) -> Result<(), (StatusCode, Json<Value>)> {
    if code.len() > MAX_CODE {
        return Err(no(StatusCode::BAD_REQUEST, "That's too much code. The limit is 64 KB."));
    }
    Ok(())
}

async fn remove(State(hall): State<Arc<Hall>>, headers: HeaderMap) -> Reply {
    let who = caller_is(&hall, &headers)?;
    if !hall.accounts.delete_bot(who.account)? {
        return Err(no(StatusCode::NOT_FOUND, NO_BOT));
    }
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct Test {
    /// What to try: this code, or a saved version, or else the one that plays.
    code: Option<String>,
    version: Option<i64>,
    /// Left out, a longer test goes through all of them.
    map: Option<usize>,
    mode: Option<usize>,
    #[serde(default)]
    opponent: Opponent,
    #[serde(default)]
    matches: usize,
}

/// One of the first three, or a doctrine for the built-in bot.
#[derive(Default, Deserialize)]
struct Opponent {
    code: Option<String>,
    version: Option<i64>,
    player: Option<String>,
    #[serde(flatten)]
    doctrine: HashMap<String, Value>,
}

/// One side of a test match.
struct Side {
    /// The code, or none for a built-in bot.
    code: Option<String>,
    doctrine: Value,
    place: Option<Place>,
    session: Option<Session>,
    last: Value,
    printed: String,
    slowest: u64,
    problems: Vec<Value>,
    failed: u32,
    /// Somebody else's: what goes wrong in it is not for the caller to see.
    private: bool,
}

impl Side {
    fn new(code: Option<String>, doctrine: Value) -> Self {
        Side {
            code,
            doctrine,
            place: None,
            session: None,
            last: Value::Null,
            printed: String::new(),
            slowest: 0,
            problems: vec![],
            failed: 0,
            private: false,
        }
    }

    async fn begin(&mut self, hall: &Hall) -> Result<(), Trouble> {
        self.session = None; // makes room for the next, in the same place
        if let Some(code) = &self.code {
            let (session, printed) = start(hall, &mut self.place, code).await?;
            (self.session, self.printed) = (Some(session), printed);
        }
        (self.last, self.failed) = (Value::Null, 0);
        Ok(())
    }

    async fn orders(
        &mut self,
        game: &mut Value,
        sim: &Sim,
        you: usize,
        hand: &[sim::Card],
        seed: i64,
    ) -> Result<sim::Orders, Trouble> {
        if let Some(session) = &mut self.session {
            game["you"] = you.into();
            game["hand"] = room::hand_json(hand);
            game["last"] = self.last.take();
            match session.ask(&json!({ "game": game })).await {
                Ok(r) => {
                    self.slowest = self.slowest.max(r["ms"].as_u64().unwrap_or(0));
                    self.printed += &printed(&r);
                    return Ok(sim::read_orders(&r["orders"], hand));
                }
                Err(Trouble::Bot(e)) => {
                    self.failed += 1;
                    self.problems.push(json!({"turn": sim.turn, "error": e}));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(planner::plan(sim, you, hand, &self.doctrine, seed))
    }
}

/// Matches that don't count for anything, played as fast as they go.
async fn test(State(hall): State<Arc<Hall>>, headers: HeaderMap, Json(t): Json<Test>) -> Reply {
    let who = allowed(&hall, &headers)?;
    let saved = |v: i64| hall.accounts.version_code(who.account, v)?.ok_or(no(StatusCode::NOT_FOUND, NO_VERSION));
    let mine = match (t.code, t.version) {
        (Some(code), _) => code,
        (_, Some(v)) => saved(v)?,
        _ => hall.accounts.bot(who.account)?.ok_or(no(StatusCode::NOT_FOUND, NO_BOT))?.code,
    };
    let o = t.opponent;
    let secret = o.player.is_some();
    let theirs = match (o.code, o.version, o.player) {
        (Some(code), ..) => Some(code),
        (_, Some(v), _) => Some(saved(v)?),
        (.., Some(name)) => {
            let none = no(StatusCode::NOT_FOUND, "Nobody by that name has a hosted bot in ranked play.");
            Some(hall.accounts.rival(&name)?.ok_or(none)?)
        }
        _ => None,
    };
    too_long(&mine)?;
    too_long(theirs.as_deref().unwrap_or_default())?;
    let _place = hall.hosted.tests.acquire().await;
    let began = Instant::now();
    let mut sides = [Side::new(Some(mine), Value::Null), Side::new(theirs, json!(o.doctrine))];
    sides[1].private = secret;
    let wanted = t.matches.clamp(1, MAX_MATCHES);
    let (mut results, mut last) = (vec![], Value::Null);
    let mut deals = 0;
    for i in 0..wanted {
        // Matches come in pairs with the same cards and the sides swapped, so luck evens out.
        if i % 2 == 0 {
            deals = rand::rng().random();
        }
        let mode = t.mode.unwrap_or(i / 2 % 3).min(2);
        let map = t.map.unwrap_or(i / 6 % 3).min(2);
        let (result, score, shown) = test_match(&hall, &mut sides, i % 2, map, mode, deals).await?;
        results.push(json!({"map": map, "mode": mode, "you": i % 2, "result": result, "score": score}));
        last = shown;
        if result == "stopped" || began.elapsed() > LONG_TEST {
            break;
        }
    }
    let count = |what: &str| results.iter().filter(|r| r["result"] == what).count();
    let mut out = json!({"wins": count("won"), "losses": count("lost"), "draws": count("draw"),
        "slowest_ms": sides[0].slowest, "problems": sides[0].problems});
    if sides[1].code.is_some() {
        // Somebody else's bot keeps its errors to itself.
        out["opponent"] = json!({"slowest_ms": sides[1].slowest, "failed": sides[1].problems.len(),
            "problems": if sides[1].private { &[][..] } else { &sides[1].problems }});
    }
    if wanted == 1 {
        for (k, v) in results[0].as_object().unwrap().iter().chain(last.as_object().unwrap()) {
            out[k] = v.clone();
        }
        out["printed"] = sides[0].printed.clone().into();
    } else {
        out["matches"] = results.into();
    }
    Ok(Json(out))
}

/// Side 0 sits at `you`. Gives its result, the score with it first, and the match to look at.
async fn test_match(
    hall: &Hall,
    sides: &mut [Side; 2],
    you: usize,
    map: usize,
    mode: usize,
    deals: u64,
) -> Result<(&'static str, Value, Value), (StatusCode, Json<Value>)> {
    sides[0].begin(hall).await?;
    if let Err(e) = sides[1].begin(hall).await {
        return Err(match e {
            Trouble::Bot(_) if sides[1].private => no(StatusCode::CONFLICT, "Their bot wouldn't start."),
            Trouble::Bot(e) => no(StatusCode::BAD_REQUEST, &format!("The opponent wouldn't start. {e}")),
            e => e.into(),
        });
    }
    let mut sim = Sim::new(map, mode as u8, 2, 12);
    let mut g = game(map, mode, 12, json!(sim.board()), 0);
    let start = sim.state();
    let mut turns = vec![];
    let mut deals = StdRng::seed_from_u64(deals);
    let mut seed = || deals.random_range(1..0x7fff_ffff);
    while !sim.over && sides[0].failed < 3 {
        let turn = sim.turn as u32;
        let hands = [sim::deal(seed()), sim::deal(seed())];
        g["turn"] = turn.into();
        g["state"] = sim.state();
        let mut orders = [sim::Orders::default(); 2];
        for (i, side) in sides.iter_mut().enumerate() {
            let seat = if i == 0 { you } else { 1 - you };
            orders[seat] = side.orders(&mut g, &sim, seat, &hands[seat], seed().into()).await?;
        }
        let events = sim.resolve(&orders, &hands);
        let shown = room::reveal_json(turn, &orders, &hands, &events, &sim);
        for side in sides.iter_mut() {
            side.last = json!({"orders": shown["orders"], "hands": shown["hands"], "events": shown["events"]});
        }
        turns.push(shown);
    }
    let result = match (sim.over, sim.winner) {
        (false, _) => "stopped",
        (_, None) => "draw",
        (_, Some(w)) if w == you => "won",
        _ => "lost",
    };
    Ok((
        result,
        json!([sim.score[you], sim.score[1 - you]]),
        json!({"board": sim.board(), "start": start, "turns": turns}),
    ))
}

#[derive(Deserialize)]
struct Visit {
    code: String,
}

/// Sends your bot to a room, so you can play against it.
async fn join(State(hall): State<Arc<Hall>>, headers: HeaderMap, Json(v): Json<Visit>) -> Reply {
    let who = allowed(&hall, &headers)?;
    let bot = hall.accounts.bot(who.account)?.ok_or(no(StatusCode::NOT_FOUND, NO_BOT))?;
    let busy = no(StatusCode::SERVICE_UNAVAILABLE, "Too many bots are out visiting. Try again in a few minutes.");
    let place = hall.hosted.visits.clone().try_acquire_owned().map_err(|_| busy)?;
    let mut client = Client::new(hall, who);
    let go = FromClient::Join { code: v.code, name: String::new(), doctrine: Value::Null };
    client.send(go).map_err(|e| no(StatusCode::CONFLICT, e))?;
    tokio::spawn(async move {
        client.play(bot, false).await;
        drop(place);
    });
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        let a = Accounts::in_memory();
        let id = |name: &str| a.who(&a.sign_up(name, "correct horse").unwrap().1).unwrap().account;
        let (ann, bob) = (id("Ann"), id("Bob"));
        assert_eq!(a.save_bot(ann, "one", "first", true).unwrap(), 1);
        assert_eq!(a.save_bot(ann, "two", "", false).unwrap(), 2);
        assert_eq!(a.bot(ann).unwrap().unwrap().code, "one", "kept for later");
        assert!(a.use_version(ann, 2).unwrap() && !a.use_version(ann, 3).unwrap());
        assert!(a.version_code(bob, 1).unwrap().is_none() && a.rival("ann").unwrap().is_none());
        a.rank_bot(ann, true).unwrap();
        assert_eq!(a.rival("ann").unwrap().as_deref(), Some("two"));
        a.count_match(ann, 2, Some(true));
        a.count_match(ann, 2, None);
        let v = a.versions(ann).unwrap();
        assert_eq!(
            (&v[0]["wins"], &v[0]["draws"], &v[1]["wins"], &v[1]["note"]),
            (&json!(1), &json!(1), &json!(0), &json!("first"))
        );
        for i in 0..MAX_VERSIONS + 5 {
            a.save_bot(ann, &i.to_string(), "", false).unwrap();
        }
        assert_eq!(a.versions(ann).unwrap().len() as i64, MAX_VERSIONS + 1, "the one that plays is never thrown away");
        assert_eq!(a.bot(ann).unwrap().unwrap().code, "two");
        a.after_match(ann, 2, Some("broke"), true);
        assert!(!a.bot(ann).unwrap().unwrap().ranked);
        assert!(a.delete_bot(ann).unwrap() && a.versions(ann).unwrap().is_empty());
    }
}
