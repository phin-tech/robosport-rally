//! Robosport Rally's match server: a WebSocket at /ws, and the browser build of the game at /.
//!
//! RALLY_ADDR     where to listen, 0.0.0.0:8788 by default
//! RALLY_WEB_DIR  folder with the exported web build (optional)

mod room;

use axum::{
    Router,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderValue, StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
    routing::get,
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
use tokio::{sync::mpsc, time::Instant};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

const MAX_ROOMS: usize = 500;
const MAX_CONNECTIONS: usize = 1000;
const MAX_MESSAGE: usize = 16 * 1024;
/// Messages a client may send in any one second.
const MAX_RATE: u32 = 30;
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENT_LIMIT: Duration = Duration::from_secs(50);

#[derive(Default)]
struct Hall {
    rooms: Mutex<HashMap<String, Room>>,
    next_conn: AtomicU64,
    connections: AtomicUsize,
}

impl Hall {
    fn rooms(&self) -> MutexGuard<'_, HashMap<String, Room>> {
        self.rooms.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum FromClient {
    List,
    Create { name: String, config: Config, #[serde(default)] doctrine: Value },
    Join { code: String, name: String, #[serde(default)] doctrine: Value },
    Rejoin { code: String, token: String },
    Configure { config: Config },
    Bot { seat: usize, #[serde(default)] doctrine: Value },
    Start,
    Orders { turn: u32, #[serde(default)] orders: Value },
    Done { turn: u32, hash: String, over: bool, winner: i64 },
    Again,
    Leave,
}

#[tokio::main]
async fn main() {
    let hall = Arc::new(Hall::default());
    tokio::spawn(housekeeping(hall.clone()));
    let mut app = Router::new().route("/health", get(|| async { "ok" })).route("/ws", get(upgrade));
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
                    Ok(m) => handle(hall, conn, &mut code, &tx, m),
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
    tx: &mpsc::Sender<String>,
    msg: FromClient,
) -> Result<(), &'static str> {
    let mut rooms = hall.rooms();
    // Taking a seat gives up any other one.
    if matches!(msg, FromClient::Create { .. } | FromClient::Join { .. } | FromClient::Rejoin { .. } | FromClient::Leave)
        && let Some(r) = code.take().and_then(|c| rooms.get_mut(&c))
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
            room.join(conn, &name, doctrine, tx.clone())?;
            rooms.insert(fresh.clone(), room);
            *code = Some(fresh);
        }
        FromClient::Join { code: c, name, doctrine } => {
            let c = c.trim().to_uppercase();
            rooms.get_mut(&c).ok_or("There's no room with that code.")?.join(conn, &name, doctrine, tx.clone())?;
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
