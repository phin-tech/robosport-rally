//! Robosport Rally's match server: a WebSocket at /ws, accounts under /api, and the browser build of
//! the game at /.
//!
//!   POST   /api/accounts  {name, password}  sign up; returns {name, token}
//!   POST   /api/sessions  {name, password}  sign in; returns {name, token}
//!   GET    /api/me        whose token this is
//!   DELETE /api/sessions  sign out
//!
//! The last two take the token as `Authorization: Bearer <token>`. On the WebSocket, send it as
//! {"t": "auth", "token": "..."} before taking a seat. Everything else works without an account.
//!
//! `rally-server set-password NAME` reads a new password from standard input.
//!
//! RALLY_ADDR     where to listen, 0.0.0.0:8788 by default
//! RALLY_DATA_DIR where the accounts database lives, ./data by default
//! RALLY_WEB_DIR  folder with the exported web build (optional)

mod accounts;
mod room;

use accounts::{Accounts, Limiter, Refused};
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{AUTHORIZATION, CACHE_CONTROL},
    },
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::{SinkExt, StreamExt};
use room::{Config, Room, random_code};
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

const MAX_ROOMS: usize = 500;
const MAX_CONNECTIONS: usize = 1000;
const MAX_MESSAGE: usize = 16 * 1024;
/// Messages a client may send in any one second.
const MAX_RATE: u32 = 30;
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
    next_conn: AtomicU64,
    connections: AtomicUsize,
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
            next_conn: AtomicU64::default(),
            connections: AtomicUsize::default(),
        }
    }

    fn rooms(&self) -> MutexGuard<'_, HashMap<String, Room>> {
        self.rooms.lock().unwrap_or_else(|e| e.into_inner())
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
        name: String,
        config: Config,
        #[serde(default)]
        doctrine: Value,
    },
    Join {
        code: String,
        name: String,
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
        hash: String,
        over: bool,
        winner: i64,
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
    let mut app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(upgrade))
        .route("/api/accounts", post(sign_up))
        .route("/api/sessions", post(sign_in).delete(sign_out))
        .route("/api/me", get(me))
        .layer(DefaultBodyLimit::max(4096));
    if let Ok(dir) = std::env::var("RALLY_WEB_DIR") {
        app = app.fallback_service(ServeDir::new(dir).precompressed_gzip());
    }
    // Browsers must check for a new build each time, or they mix files from two versions.
    let app = app
        .layer(SetResponseHeaderLayer::overriding(CACHE_CONTROL, HeaderValue::from_static("no-cache")))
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
        Ok(true) => eprintln!("Done. They've been signed out everywhere."),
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

async fn me(State(hall): State<Arc<Hall>>, headers: HeaderMap) -> Reply {
    match bearer(&headers).and_then(|t| hall.accounts.who(t)) {
        Some(name) => Ok(Json(json!({ "name": name }))),
        None => Err(no(StatusCode::UNAUTHORIZED, "You're not signed in.")),
    }
}

// --- Matches ---

async fn housekeeping(hall: Arc<Hall>) {
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    loop {
        tick.tick().await;
        let mut rooms = hall.rooms();
        rooms.values_mut().for_each(Room::advance);
        rooms.retain(|_, r| !r.is_stale());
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
    let conn = hall.next_conn.fetch_add(1, Ordering::Relaxed) + 1;
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::channel::<String>(128);
    let mut code: Option<String> = None;
    let mut account: Option<String> = None;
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
                if count > MAX_RATE { break }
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
    if let Some(code) = code
        && let Some(room) = hall.rooms().get_mut(&code)
    {
        room.leave(conn, false);
    }
}

fn handle(
    hall: &Hall,
    conn: u64,
    code: &mut Option<String>,
    account: &mut Option<String>,
    tx: &mpsc::Sender<String>,
    msg: FromClient,
) -> Result<(), &'static str> {
    let msg = match msg {
        FromClient::Auth { token } => {
            *account = hall.accounts.who(&token);
            let _ = tx.try_send(json!({"t": "account", "name": account}).to_string());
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
    let mut rooms = hall.rooms();
    // Taking a seat gives up any other one.
    if matches!(
        msg,
        FromClient::Create { .. } | FromClient::Join { .. } | FromClient::Rejoin { .. } | FromClient::Leave
    ) && let Some(r) = code.take().and_then(|c| rooms.get_mut(&c))
    {
        r.leave(conn, true);
    }
    match msg {
        FromClient::List => {
            let open: Vec<Value> = rooms.values().filter_map(Room::listing).take(30).collect();
            let _ = tx.try_send(json!({"t": "rooms", "rooms": open}).to_string());
        }
        FromClient::Create { name, config, doctrine } => {
            if rooms.len() >= MAX_ROOMS {
                return Err("The server is full. Try again in a few minutes.");
            }
            let mut fresh = random_code(4);
            while rooms.contains_key(&fresh) {
                fresh = random_code(4);
            }
            let mut room = Room::new(fresh.clone(), config);
            room.join(conn, &name, account.is_some(), doctrine, tx.clone())?;
            rooms.insert(fresh.clone(), room);
            *code = Some(fresh);
        }
        FromClient::Join { code: c, name, doctrine } => {
            let c = c.trim().to_uppercase();
            rooms.get_mut(&c).ok_or("There's no room with that code.")?.join(
                conn,
                &name,
                account.is_some(),
                doctrine,
                tx.clone(),
            )?;
            *code = Some(c);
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
                FromClient::Orders { turn, orders } => room.orders(conn, turn, &orders),
                FromClient::Done { turn, hash, over, winner } => room.done(conn, turn, hash, over, winner),
                FromClient::Again => room.again(conn),
                _ => {}
            }
        }
    }
    Ok(())
}

fn seat_name(hall: &Hall, account: &Option<String>, asked: String) -> Result<String, &'static str> {
    if let Some(name) = account {
        return Ok(name.clone());
    }
    let name = room::tidy_name(&asked);
    if hall.accounts.is_taken(&name) {
        return Err("That name belongs to an account. Sign in, or pick another name.");
    }
    Ok(name)
}
