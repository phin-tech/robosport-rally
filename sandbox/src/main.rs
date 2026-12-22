//! Runs hosted bots: Python written by strangers, in Monty workers.
//!
//! This is a program of its own so it can run where there's nothing to steal. It gets no database, no
//! secrets and no way out to the network. Monty keeps bots inside the interpreter, each match has a
//! worker process to itself, and the container around this is the wall behind both.
//!
//! One connection is one bot for one match, in lines of JSON:
//!   {"code": "..."}   run the bot's module                    -> {"ok": true, "printed": "..."}
//!   {"game": {...}}   call think(game). Globals are kept      -> {"orders": ..., "ms": 3, "printed": "..."}
//! Either can answer {"error": "...", "printed": "..."} instead, with "ours": true if it isn't the bot's fault. After running out of time or memory
//! the bot starts again from its code, with its globals gone.
//!
//! RALLY_SANDBOX_ADDR where to listen, 127.0.0.1:8789 by default
//! RALLY_MONTY        the worker binary, "monty" by default

use monty_pool::{Checkout, Pool, PoolConfig, PoolError, ReplConfig, ResumeValue, TurnEvent, on_print_sync};
use monty_types::{MontyObject, OsPolicy, ResourceLimits, SleepMode};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

const BOTS: usize = 10;
const THINKING: Duration = Duration::from_secs(1);
/// Kills a worker that doesn't stop by itself.
const HARD_STOP: Duration = Duration::from_secs(3);
const MEMORY: usize = 32 << 20;
const PRINTED: usize = 4000;
const ANSWER: usize = 16_000;

/// JSON both ways, so bots deal in plain dicts and lists. The names are unlikely to be a bot's own.
const TURN: &str = "import json as _rally_json\n_rally_json.dumps(think(_rally_json.loads(_rally_game)))";

#[tokio::main]
async fn main() {
    let addr = std::env::var("RALLY_SANDBOX_ADDR").unwrap_or_else(|_| "127.0.0.1:8789".into());
    let mut config = PoolConfig::subprocess(std::env::var("RALLY_MONTY").unwrap_or_else(|_| "monty".into()));
    config.min_processes = 1;
    config.max_processes = BOTS;
    config.checkout_timeout = Some(Duration::from_secs(3));
    config.request_timeout = Some(HARD_STOP);
    config.max_checkouts_per_worker = Some(1); // nothing one bot did can reach the next
    config.max_decode_bytes = 16 << 20;
    let pool = Arc::new(Pool::new(config).await.unwrap_or_else(|e| panic!("can't start Monty: {e}")));
    let listener = TcpListener::bind(&addr).await.unwrap_or_else(|e| panic!("can't listen on {addr}: {e}"));
    println!("running bots on {addr}");
    let serve = async {
        loop {
            match listener.accept().await {
                Ok((socket, _)) => {
                    let pool = pool.clone();
                    tokio::spawn(async move {
                        let _ = serve(socket, &pool).await;
                    });
                }
                Err(e) => {
                    eprintln!("accept: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    };
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
    tokio::select! { _ = serve => {}, _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
}

async fn serve(socket: TcpStream, pool: &Pool) -> std::io::Result<()> {
    let (read, mut write) = socket.into_split();
    let mut lines = BufReader::new(read).lines();
    let mut code = String::new();
    let mut session: Option<Checkout> = None;
    while let Some(line) = lines.next_line().await? {
        let Ok(mut msg) = serde_json::from_str::<Value>(&line) else { break };
        let mut printed = Printed::default();
        let reply = if let Some(c) = msg["code"].as_str() {
            code = c.to_string();
            start(pool, &code, &mut session, &mut printed).await.map(|()| json!({"ok": true}))
        } else {
            think(pool, &code, &mut session, msg["game"].take(), &mut printed).await
        };
        let mut reply = reply.unwrap_or_else(|e| json!({"error": e.text, "ours": e.ours}));
        reply["printed"] = printed.take().into();
        write.write_all(format!("{reply}\n").as_bytes()).await?;
    }
    if let Some(s) = session {
        s.terminate().await;
    }
    Ok(())
}

async fn start(pool: &Pool, code: &str, session: &mut Option<Checkout>, printed: &mut Printed) -> Result<(), Trouble> {
    *session = None;
    let config = ReplConfig {
        script_name: "bot.py".into(),
        limits: Some(ResourceLimits {
            max_feed_duration: Some(THINKING),
            max_memory: Some(MEMORY),
            max_recursion_depth: 200,
            max_suspensions: 100,
            ..ResourceLimits::default()
        }),
        os_policy: OsPolicy { sleep: SleepMode::Zero, ..OsPolicy::default() },
        ..ReplConfig::default()
    };
    let mut fresh = pool.checkout(&config).await.map_err(|e| explain(&e))?;
    run(&mut fresh, code, vec![], printed).await.map_err(|e| explain(&e))?;
    // Whether there's a think() to call, before a match depends on it.
    run(&mut fresh, "think", vec![], printed)
        .await
        .map_err(|_| bots_fault("Your code has to define a function called think(game)."))?;
    *session = Some(fresh);
    Ok(())
}

async fn think(
    pool: &Pool,
    code: &str,
    session: &mut Option<Checkout>,
    game: Value,
    printed: &mut Printed,
) -> Result<Value, Trouble> {
    if session.is_none() {
        start(pool, code, session, printed).await?;
    }
    let began = Instant::now();
    let inputs = vec![("_rally_game".to_string(), MontyObject::string(game.to_string()))];
    match run(session.as_mut().unwrap(), TURN, inputs, printed).await {
        Ok(out) => {
            let text = out.as_ref().as_str().unwrap_or("null");
            if text.len() > ANSWER {
                return Err(bots_fault(
                    "think() returned too much. It should be a list of three lists of five orders.",
                ));
            }
            let orders: Value =
                serde_json::from_str(text).map_err(|e| bots_fault(format!("think() returned bad orders: {e}")))?;
            Ok(json!({"orders": orders, "ms": began.elapsed().as_millis() as u64}))
        }
        Err(e) => {
            if spoiled(&e) {
                *session = None;
            }
            Err(explain(&e))
        }
    }
}

/// Runs a piece of code to the end. Bots have nobody outside to call, so every request gets a no.
async fn run(
    session: &mut Checkout,
    code: &str,
    inputs: Vec<(String, MontyObject)>,
    printed: &mut Printed,
) -> Result<MontyObject, PoolError> {
    let sink = printed.clone();
    let mut on_print = on_print_sync(move |_, text| sink.add(text));
    let mut event = session.feed(code, inputs, vec![], true, &mut on_print).await?;
    loop {
        event = match event {
            TurnEvent::Complete(value) => return Ok(value),
            TurnEvent::NameLookup { .. } => session.resume_name_lookup(None::<MontyObject>, &mut on_print).await?,
            TurnEvent::FunctionCall { .. } => session.resume(ResumeValue::NotFound, &mut on_print).await?,
            TurnEvent::OsCall { .. } => session.resume(ResumeValue::NotHandled, &mut on_print).await?,
            _ => return Err(PoolError::Protocol("bots can't wait for anything outside".into())),
        };
    }
}

/// Whether the worker is gone, or stopped halfway through something and can't be trusted.
fn spoiled(e: &PoolError) -> bool {
    match e {
        PoolError::Runtime(e) => ["TimeoutError", "MemoryError"].contains(&e.exc_type().to_string().as_str()),
        _ => true,
    }
}

struct Trouble {
    text: String,
    ours: bool,
}

fn bots_fault(text: impl Into<String>) -> Trouble {
    Trouble { text: text.into(), ours: false }
}

fn explain(e: &PoolError) -> Trouble {
    let ours = !matches!(
        e,
        PoolError::Runtime(_) | PoolError::Timeout { .. } | PoolError::CpuLimit { .. } | PoolError::Crashed { .. }
    );
    let text: String = match e {
        PoolError::Runtime(e) => e.to_string(),
        PoolError::Timeout { .. } | PoolError::CpuLimit { .. } => "Took too long and was stopped.".into(),
        PoolError::Crashed { .. } => "The bot crashed its interpreter.".into(),
        PoolError::Exhausted => "All the places for running bots are taken. Try again soon.".into(),
        e => {
            eprintln!("sandbox: {e}");
            "The sandbox had a problem running this.".into()
        }
    };
    Trouble { text: text.chars().take(PRINTED).collect(), ours }
}

/// What a bot printed, up to a limit.
#[derive(Clone, Default)]
struct Printed(Arc<Mutex<String>>);

impl Printed {
    fn add(&self, text: &str) {
        let mut all = self.0.lock().unwrap();
        let room = PRINTED.saturating_sub(all.len());
        all.extend(text.char_indices().take_while(|(i, c)| i + c.len_utf8() <= room).map(|(_, c)| c));
    }
    fn take(&self) -> String {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}
