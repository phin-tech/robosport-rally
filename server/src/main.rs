//! Robosport Rally's match server: a WebSocket at /ws, accounts and rules under /api, and the browser
//! build of the game at /. docs/API.md describes all of it for people writing bots.
//!
//! `rally-server set-password NAME` reads a new password from standard input.
//!
//! RALLY_ADDR     where to listen, 0.0.0.0:8788 by default
//! RALLY_DATA_DIR where the accounts database lives, ./data by default
//! RALLY_SANDBOX  address of the sandbox that runs hosted bots (optional)
//! RALLY_SANDBOX_POOL  or NAMESPACE/NAME of a pool of them, on Kubernetes (optional)
//! RALLY_WEB_DIR  folder with the exported web build (optional)
//! RALLY_PYTHON_DIR  folder with Monty for browsers, from scripts/get-monty-web.sh, to test bots in them (optional)

mod accounts;
mod hosted;
mod ladder;
mod places;
mod planner;
mod room;
mod sim;
mod site;

use accounts::{Accounts, Identity, Limiter, Refused};
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use futures_util::{SinkExt, StreamExt};
use hosted::Hosted;
use ladder::{Queue, Waiting};
use room::{Config, Room, Standing, random_code};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Semaphore, mpsc},
    time::Instant,
};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

/// Goes up when a message changes in a way that would break an existing client.
const VERSION: u32 = 1;
const MAX_ROOMS: usize = 500;
const MAX_CONNECTIONS: usize = 1000;
const MAX_MESSAGE: usize = 16 * 1024;
/// Messages a client may send in any one second.
const MAX_RATE: u32 = 100;
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENT_LIMIT: Duration = Duration::from_secs(50);

struct Hall {
    accounts: Accounts,
    /// Each password hash takes 19 MB and a core for a moment, so only a few run at once.
    hashing: Semaphore,
    sign_ins: Limiter,
    sign_ins_to: Limiter,
    sign_ups: Limiter,
    rooms: Mutex<HashMap<String, Room>>,
    /// Lock `rooms` first.
    queue: Mutex<Queue>,
    next_conn: AtomicU64,
    connections: AtomicUsize,
    hosted: Hosted,
}

impl Hall {
    fn new(accounts: Accounts) -> Self {
        let quarter_hour = Duration::from_secs(900);
        Hall {
            accounts,
            hashing: Semaphore::new(2),
            sign_ins: Limiter::new(20, quarter_hour),
            sign_ins_to: Limiter::new(60, quarter_hour),
            sign_ups: Limiter::new(10, Duration::from_secs(3600)),
            rooms: Mutex::default(),
            queue: Mutex::default(),
            next_conn: AtomicU64::default(),
            connections: AtomicUsize::default(),
            hosted: Hosted::from_env(),
        }
    }

    fn new_conn(&self) -> u64 {
        self.next_conn.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn rooms(&self) -> MutexGuard<'_, HashMap<String, Room>> {
        self.rooms.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum FromClient {
    Auth {
        token: String,
    },
    List,
    Create {
        #[serde(default)]
        name: String,
        config: Config,
        #[serde(default)]
        doctrine: Value,
    },
    Join {
        code: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        doctrine: Value,
    },
    /// Wait for a ranked match.
    Queue {
        #[serde(default)]
        doctrine: Value,
    },
    Rejoin {
        code: String,
        token: String,
    },
    Configure {
        config: Config,
    },
    Bot {
        seat: usize,
        #[serde(default)]
        doctrine: Value,
    },
    Start,
    Orders {
        turn: u32,
        #[serde(default)]
        orders: Value,
    },
    Done {
        turn: u32,
    },
    Again,
    Leave,
}

#[tokio::main]
async fn main() {
    let dir = std::path::PathBuf::from(std::env::var("RALLY_DATA_DIR").unwrap_or_else(|_| "data".into()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("can't make {}: {e}", dir.display()));
    let accounts = Accounts::open(&dir.join("rally.db")).expect("can't open the accounts database");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        return command(&accounts, &args);
    }
    let hall = Arc::new(Hall::new(accounts));
    tokio::spawn(housekeeping(hall.clone()));
    tokio::spawn(hosted::keep_playing(hall.clone()));
    let mut app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(upgrade))
        .route("/api/accounts", post(sign_up))
        .route("/api/sessions", post(sign_in).delete(sign_out))
        .route("/api/me", get(me))
        .route("/api/keys", get(list_keys).post(new_key))
        .route("/api/keys/{id}", delete(delete_key))
        .route("/api/ladder", get(show_ladder))
        .route("/api/matches", get(list_matches))
        .route("/api/matches/{id}", get(show_match))
        .route("/api/rules", get(rules))
        .merge(hosted::routes())
        .merge(site::routes())
        .layer(DefaultBodyLimit::max(4096));
    if let Ok(dir) = std::env::var("RALLY_WEB_DIR") {
        app = app.nest_service("/game/", ServeDir::new(dir).precompressed_gzip());
    }
    if let Ok(dir) = std::env::var("RALLY_PYTHON_DIR") {
        app = app.nest_service("/bots/python/component/", ServeDir::new(dir).precompressed_gzip());
    }
    // Browsers must check for a new build each time, or they mix files from two versions.
    let app = app
        .layer(SetResponseHeaderLayer::if_not_present(CACHE_CONTROL, HeaderValue::from_static("no-cache")))
        .with_state(hall);
    let addr = std::env::var("RALLY_ADDR").unwrap_or_else(|_| "0.0.0.0:8788".into());
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| panic!("can't listen on {addr}: {e}"));
    println!("listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
            tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
            // Open sockets would hold the shutdown up for as long as people keep playing.
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_secs(2)).await;
                std::process::exit(0);
            });
        })
        .await
        .unwrap();
}

fn command(accounts: &Accounts, args: &[String]) {
    let [cmd, name] = args else {
        return eprintln!("usage: rally-server [set-password NAME]");
    };
    if cmd != "set-password" {
        return eprintln!("unknown command {cmd}");
    }
    eprintln!("New password for {name}:");
    let mut password = String::new();
    std::io::stdin().read_line(&mut password).unwrap();
    match accounts.reset_password(name, password.trim_end_matches(['\r', '\n'])) {
        Ok(true) => eprintln!("Done. They've been signed out everywhere, and their API keys are gone."),
        Ok(false) => eprintln!("There's no account called {name}."),
        Err(e) => eprintln!("Not changed: {e:?}"),
    }
}

// --- Accounts ---

#[derive(Deserialize)]
struct Login {
    name: String,
    password: String,
}

type Reply = Result<Json<Value>, (StatusCode, Json<Value>)>;

fn no(status: StatusCode, why: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": why })))
}

impl From<Refused> for (StatusCode, Json<Value>) {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Invalid(why) => no(StatusCode::BAD_REQUEST, why),
            Refused::Taken => no(StatusCode::CONFLICT, "That username is taken."),
            Refused::WrongPassword => no(StatusCode::UNAUTHORIZED, "Wrong username or password."),
            Refused::Broken => no(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the server."),
        }
    }
}

/// The player's address as Cloudflare reports it. Only the tunnel and the home network can reach us,
/// and on the home network everyone shares one allowance.
fn caller(headers: &HeaderMap) -> String {
    headers.get("cf-connecting-ip").and_then(|v| v.to_str().ok()).unwrap_or("local").to_string()
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

/// Password hashing would hold up everybody's matches on the async threads, so it gets its own.
async fn hashed(
    hall: Arc<Hall>,
    work: impl FnOnce(&Accounts) -> Result<(String, String), Refused> + Send + 'static,
) -> Reply {
    let _turn = hall.hashing.acquire().await;
    let accounts = hall.clone();
    let done = tokio::task::spawn_blocking(move || work(&accounts.accounts)).await;
    let (name, token) = done.unwrap_or(Err(Refused::Broken))?;
    Ok(Json(json!({"name": name, "token": token})))
}

const TOO_MANY: &str = "Too many tries. Wait a while and try again.";

async fn sign_up(State(hall): State<Arc<Hall>>, headers: HeaderMap, Json(l): Json<Login>) -> Reply {
    if !hall.sign_ups.allow(&caller(&headers)) {
        return Err(no(StatusCode::TOO_MANY_REQUESTS, TOO_MANY));
    }
    hashed(hall, move |a| a.sign_up(&l.name, &l.password)).await
}

async fn sign_in(State(hall): State<Arc<Hall>>, headers: HeaderMap, Json(l): Json<Login>) -> Reply {
    if !hall.sign_ins.allow(&caller(&headers)) || !hall.sign_ins_to.allow(&l.name.to_lowercase()) {
        return Err(no(StatusCode::TOO_MANY_REQUESTS, TOO_MANY));
    }
    hashed(hall, move |a| a.sign_in(&l.name, &l.password)).await
}

async fn sign_out(State(hall): State<Arc<Hall>>, headers: HeaderMap) -> Reply {
    if let Some(token) = bearer(&headers) {
        hall.accounts.sign_out(token)?;
    }
    Ok(Json(json!({})))
}

fn caller_is(hall: &Hall, headers: &HeaderMap) -> Result<Identity, (StatusCode, Json<Value>)> {
    bearer(headers).and_then(|t| hall.accounts.who(t)).ok_or(no(StatusCode::UNAUTHORIZED, "You're not signed in."))
}

/// A leaked key shouldn't be able to make more keys, so managing them takes a session.
fn person(hall: &Hall, headers: &HeaderMap) -> Result<i64, (StatusCode, Json<Value>)> {
    match caller_is(hall, headers)? {
        i if i.program => Err(no(StatusCode::FORBIDDEN, "Sign in with your password to manage API keys.")),
        i => Ok(i.account),
    }
}

async fn me(State(hall): State<Arc<Hall>>, headers: HeaderMap) -> Reply {
    let i = caller_is(&hall, &headers)?;
    Ok(Json(json!({"name": i.name, "program": i.program})))
}

async fn list_keys(State(hall): State<Arc<Hall>>, headers: HeaderMap) -> Reply {
    let account = person(&hall, &headers)?;
    Ok(Json(json!({"keys": hall.accounts.keys(account)?})))
}

#[derive(Deserialize)]
struct NewKey {
    label: String,
}

async fn new_key(State(hall): State<Arc<Hall>>, headers: HeaderMap, Json(k): Json<NewKey>) -> Reply {
    let account = person(&hall, &headers)?;
    let (key, secret) = hall.accounts.new_key(account, &k.label)?;
    Ok(Json(json!({"id": key.id, "label": key.label, "key": secret})))
}

async fn delete_key(State(hall): State<Arc<Hall>>, headers: HeaderMap, Path(id): Path<i64>) -> Reply {
    let account = person(&hall, &headers)?;
    if !hall.accounts.delete_key(account, id)? {
        return Err(no(StatusCode::NOT_FOUND, "You have no key with that id."));
    }
    Ok(Json(json!({})))
}

async fn show_ladder(State(hall): State<Arc<Hall>>) -> Reply {
    Ok(Json(json!({"people": hall.accounts.ladder(false)?, "bots": hall.accounts.ladder(true)?})))
}

#[derive(Deserialize)]
struct Which {
    #[serde(default)]
    ladder: String,
    name: Option<String>,
}

async fn list_matches(State(hall): State<Arc<Hall>>, Query(w): Query<Which>) -> Reply {
    Ok(Json(json!({"matches": hall.accounts.matches(w.ladder != "people", w.name.as_deref())?})))
}

async fn show_match(State(hall): State<Arc<Hall>>, Path(id): Path<i64>) -> Response {
    match hall.accounts.replay(id) {
        Some(replay) => ([(CONTENT_TYPE, "application/json")], replay).into_response(),
        None => no(StatusCode::NOT_FOUND, "There's no recording of that match.").into_response(),
    }
}

/// The numbers behind the rules, so a bot needn't copy them.
async fn rules() -> Json<Value> {
    Json(sim::rules())
}

// --- Matches ---

async fn housekeeping(hall: Arc<Hall>) {
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tick.tick().await;
        let mut rooms = hall.rooms();
        for room in rooms.values_mut() {
            room.advance();
            if let Some(result) = room.take_result() {
                match hall.accounts.record(&result) {
                    Ok((id, ratings)) => room.tell_ratings(result.program, id, ratings),
                    Err(e) => eprintln!("room {}: the result wasn't saved: {e}", room.code),
                }
            }
        }
        set_up_ranked(&hall, &mut rooms);
        rooms.retain(|_, r| !r.is_stale());
    }
}

fn unused_code(rooms: &HashMap<String, Room>) -> Result<String, &'static str> {
    if rooms.len() >= MAX_ROOMS {
        return Err("The server is full. Try again in a few minutes.");
    }
    loop {
        let code = random_code(4);
        if !rooms.contains_key(&code) {
            return Ok(code);
        }
    }
}

fn set_up_ranked(hall: &Hall, rooms: &mut HashMap<String, Room>) {
    let mut queue = hall.queue();
    while let Ok(code) = unused_code(rooms)
        && let Some(pair) = queue.pair()
    {
        let program = pair[0].who.program;
        let mut room = Room::ranked(code.clone(), program, [pair[0].who.account, pair[1].who.account]);
        let host = pair[0].conn;
        for w in pair {
            let standing = Standing { member: true, program };
            room.join(w.conn, &w.who.name, standing, w.doctrine, w.tx).expect("a new room has space");
            queue.found.insert(w.conn, code.clone());
        }
        room.start(host).expect("both seats are taken");
        rooms.insert(code, room);
    }
}

async fn upgrade(ws: WebSocketUpgrade, State(hall): State<Arc<Hall>>) -> Response {
    if hall.connections.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
        return (StatusCode::SERVICE_UNAVAILABLE, "full").into_response();
    }
    ws.max_message_size(MAX_MESSAGE).on_upgrade(move |s| async move {
        hall.connections.fetch_add(1, Ordering::Relaxed);
        client(s, &hall).await;
        hall.connections.fetch_sub(1, Ordering::Relaxed);
    })
}

async fn client(socket: WebSocket, hall: &Hall) {
    let conn = hall.new_conn();
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::channel::<String>(128);
    let mut code: Option<String> = None;
    let mut account: Option<Identity> = None;
    let _ = tx.try_send(json!({"t": "hello", "version": VERSION}).to_string());
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut heard = Instant::now();
    let (mut second, mut count) = (Instant::now(), 0);
    loop {
        tokio::select! {
            out = rx.recv() => {
                let Some(text) = out else { break };
                let send = sink.send(Message::Text(text.into()));
                if !matches!(tokio::time::timeout(Duration::from_secs(10), send).await, Ok(Ok(()))) { break }
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENT_LIMIT || sink.send(Message::Ping(vec![].into())).await.is_err() { break }
            }
            msg = stream.next() => {
                let Some(Ok(msg)) = msg else { break };
                heard = Instant::now();
                if second.elapsed() > Duration::from_secs(1) { (second, count) = (Instant::now(), 0); }
                count += 1;
                // Too fast: stop listening for a while, which slows the sender down.
                if count > MAX_RATE { tokio::time::sleep(Duration::from_secs(1).saturating_sub(second.elapsed())).await }
                let text = match msg {
                    Message::Text(t) => t,
                    Message::Close(_) => break,
                    _ => continue,
                };
                let result = match serde_json::from_str(&text) {
                    Ok(m) => handle(hall, conn, &mut code, &mut account, &tx, m),
                    Err(_) => Err("The server didn't understand that. Is your game up to date?"),
                };
                if let Err(e) = result {
                    let _ = tx.try_send(json!({"t": "error", "msg": e}).to_string());
                }
            }
        }
    }
    gone(hall, conn, code);
}

/// A connection has ended.
fn gone(hall: &Hall, conn: u64, code: Option<String>) {
    let mut rooms = hall.rooms();
    let mut queue = hall.queue();
    queue.remove(conn);
    if let Some(code) = queue.found.remove(&conn).or(code)
        && let Some(room) = rooms.get_mut(&code)
    {
        room.leave(conn, false);
    }
}

fn handle(
    hall: &Hall,
    conn: u64,
    code: &mut Option<String>,
    account: &mut Option<Identity>,
    tx: &mpsc::Sender<String>,
    msg: FromClient,
) -> Result<(), &'static str> {
    let msg = match msg {
        FromClient::Auth { token } => {
            *account = hall.accounts.who(&token);
            let name = account.as_ref().map(|a| &a.name);
            let _ = tx.try_send(json!({"t": "account", "name": name}).to_string());
            return Ok(());
        }
        // Signed in, you play under your own name. Guests can't borrow somebody else's.
        FromClient::Create { name, config, doctrine } => {
            FromClient::Create { name: seat_name(hall, account, name)?, config, doctrine }
        }
        FromClient::Join { code, name, doctrine } => {
            FromClient::Join { code, name: seat_name(hall, account, name)?, doctrine }
        }
        other => other,
    };
    let standing = Standing { member: account.is_some(), program: account.as_ref().is_some_and(|a| a.program) };
    let mut rooms = hall.rooms();
    let mut queue = hall.queue();
    if let Some(found) = queue.found.remove(&conn) {
        *code = Some(found);
    }
    // Taking a seat gives up any other one, and any place in the queue.
    if matches!(
        msg,
        FromClient::Create { .. }
            | FromClient::Join { .. }
            | FromClient::Rejoin { .. }
            | FromClient::Queue { .. }
            | FromClient::Leave
    ) {
        queue.remove(conn);
        if let Some(r) = code.take().and_then(|c| rooms.get_mut(&c)) {
            r.leave(conn, true);
        }
    }
    match msg {
        FromClient::List => {
            let open: Vec<Value> = rooms.values().filter_map(Room::listing).take(30).collect();
            let _ = tx.try_send(json!({"t": "rooms", "rooms": open}).to_string());
        }
        FromClient::Create { name, config, doctrine } => {
            let fresh = unused_code(&rooms)?;
            let mut room = Room::new(fresh.clone(), config);
            room.join(conn, &name, standing, doctrine, tx.clone())?;
            rooms.insert(fresh.clone(), room);
            *code = Some(fresh);
        }
        FromClient::Join { code: c, name, doctrine } => {
            let c = c.trim().to_uppercase();
            rooms.get_mut(&c).ok_or("There's no room with that code.")?.join(
                conn,
                &name,
                standing,
                doctrine,
                tx.clone(),
            )?;
            *code = Some(c);
        }
        FromClient::Queue { doctrine } => {
            let who = account.clone().ok_or("Sign in to play ranked matches.")?;
            let rating = hall.accounts.rating(who.account, who.program);
            let ladder = ladder::name(who.program);
            queue.add(Waiting { conn, who, rating, doctrine, tx: tx.clone(), since: Instant::now().into() })?;
            let _ = tx.try_send(json!({"t": "queued", "ladder": ladder, "rating": rating}).to_string());
        }
        FromClient::Rejoin { code: c, token } => {
            rooms.get_mut(&c).ok_or("That match is over.")?.rejoin(conn, &token, tx.clone())?;
            *code = Some(c);
        }
        FromClient::Leave => {}
        other => {
            let room = code.as_ref().and_then(|c| rooms.get_mut(c)).ok_or("You're not in a room.")?;
            match other {
                FromClient::Configure { config } => room.configure(conn, config),
                FromClient::Bot { seat, doctrine } => room.set_bot(conn, seat, doctrine),
                FromClient::Start => room.start(conn)?,
                FromClient::Orders { turn, orders } => room.orders(conn, turn, &orders)?,
                FromClient::Done { turn } => room.done(conn, turn),
                FromClient::Again => room.again(conn),
                _ => {}
            }
        }
    }
    Ok(())
}

fn seat_name(hall: &Hall, account: &Option<Identity>, asked: String) -> Result<String, &'static str> {
    if let Some(a) = account {
        return Ok(a.name.clone());
    }
    let name = room::tidy_name(&asked);
    if hall.accounts.is_taken(&name) {
        return Err("That name belongs to an account. Sign in, or pick another name.");
    }
    Ok(name)
}
