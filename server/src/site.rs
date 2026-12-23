//! The web pages around the game: a front page, puzzles, the bot editor, and the documentation. That's a guide to bots written for the
//! web, and docs/API.md as a page beside it.

use crate::Hall;
use axum::{
    Router,
    extract::Path,
    http::{
        HeaderMap, StatusCode,
        header::{ACCEPT_RANGES, CACHE_CONTROL, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_NONE_MATCH, RANGE},
    },
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, LazyLock},
};

const API: &str = include_str!("../../docs/API.md");
const SOURCE: &str = "https://github.com/phin-tech/robosport-rally/blob/main/";
static REFERENCE: LazyLock<String> = LazyLock::new(reference);

pub fn routes() -> Router<Arc<Hall>> {
    let file = |kind: &'static str, body: &'static [u8]| {
        let mut hash = DefaultHasher::new();
        body.hash(&mut hash);
        let tag = format!("\"{:x}\"", hash.finish());
        get(move |headers: HeaderMap| async move { checked(kind, body, &tag, &headers) })
    };
    let markdown = || async { ([(CONTENT_TYPE, "text/markdown; charset=utf-8")], API).into_response() };
    let media = |kind: &'static str, body: &'static [u8]| {
        get(move |headers: HeaderMap| async move { ranged(kind, body, &headers) })
    };
    Router::new()
        .route("/", get(|| async { Html(include_str!("../site/home.html")) }))
        // The game's own files are named relative to this folder, so it needs the slash.
        .route("/game", get(|| async { Redirect::permanent("/game/") }))
        .route("/home.css", file("text/css", include_bytes!("../site/home.css")))
        .route("/home.js", file("text/javascript", include_bytes!("../site/home.js")))
        .route("/turn.js", file("text/javascript", include_bytes!("../site/turn.js")))
        .route("/media/match.mp4", media("video/mp4", include_bytes!("../site/media/match.mp4")))
        .route("/media/match.jpg", media("image/jpeg", include_bytes!("../site/media/match.jpg")))
        .route("/media/rally.jpg", media("image/jpeg", include_bytes!("../site/media/rally.jpg")))
        .route("/media/salvage.jpg", media("image/jpeg", include_bytes!("../site/media/salvage.jpg")))
        .route("/media/survival.jpg", media("image/jpeg", include_bytes!("../site/media/survival.jpg")))
        .route("/puzzles", get(|| async { Html(include_str!("../site/puzzles.html")) }))
        .route("/puzzles/puzzles.css", file("text/css", include_bytes!("../site/puzzles.css")))
        .route("/puzzles/puzzles.js", file("text/javascript", include_bytes!("../site/puzzles.js")))
        .route("/puzzles/set.js", file("text/javascript", include_bytes!("../site/set.js")))
        .route("/puzzles/solver.js", file("text/javascript", include_bytes!("../site/solver.js")))
        .route("/bots", get(|| async { Html(include_str!("../site/bots.html")) }))
        .route("/bots/bots.css", file("text/css", include_bytes!("../site/bots.css")))
        .route("/bots/bots.js", file("text/javascript", include_bytes!("../site/bots.js")))
        .route("/bots/editor.js", file("text/javascript", include_bytes!("../site/editor.js")))
        .route("/bots/blocks.js", file("text/javascript", include_bytes!("../site/blocks.js")))
        .route("/bots/local.js", file("text/javascript", include_bytes!("../site/local.js")))
        .route("/bots/python/python.js", file("text/javascript", include_bytes!("../site/python.js")))
        .route("/bots/python/worker.js", file("text/javascript", include_bytes!("../site/python-worker.js")))
        .route("/engine.js", file("text/javascript", include_bytes!("../site/engine.js")))
        .route("/engine.wasm", file("application/wasm", include_bytes!("../site/engine.wasm")))
        .route("/bots/media/{name}", get(blockly_media))
        .route("/bots/example.py", file("text/x-python; charset=utf-8", include_bytes!("../../examples/bot.py")))
        .route("/docs", get(|| async { Html(include_str!("../site/guide.html")) }))
        .route("/docs/api", get(|| async { Html(REFERENCE.as_str()) }))
        .route("/docs/api.md", get(markdown))
        .route("/docs/site.css", file("text/css", include_bytes!("../site/site.css")))
        .route("/docs/board.js", file("text/javascript", include_bytes!("../site/board.js")))
        .route("/docs/viewer.js", file("text/javascript", include_bytes!("../site/viewer.js")))
        .route("/docs/sample.json", file("application/json", include_bytes!("../site/sample.json")))
        .route("/docs/bold.ttf", file("font/ttf", include_bytes!("../../game/assets/fonts/BarlowCondensed-Bold.ttf")))
}

/// "private" keeps Cloudflare from storing these, and from replacing "no-cache" with hours of its own.
/// Browsers ask each time whether their copy is still good, so a release never mixes old files with new.
fn checked(kind: &'static str, body: &'static [u8], tag: &str, headers: &HeaderMap) -> Response {
    let base = [(ETAG, tag), (CACHE_CONTROL, "private, no-cache")];
    // Something in between may have marked the tag as weak, with a W/ before it.
    if headers.get(IF_NONE_MATCH).and_then(|t| t.to_str().ok()).is_some_and(|t| t.contains(tag)) {
        return (StatusCode::NOT_MODIFIED, base).into_response();
    }
    (base, [(CONTENT_TYPE, kind)], body).into_response()
}

/// The few pictures that Blockly asks for.
async fn blockly_media(Path(name): Path<String>) -> Response {
    let (kind, body): (_, &'static [u8]) = match name.as_str() {
        "sprites.svg" => ("image/svg+xml", include_bytes!("../site/blockly/sprites.svg")),
        "delete-icon.svg" => ("image/svg+xml", include_bytes!("../site/blockly/delete-icon.svg")),
        "dropdown-arrow.svg" => ("image/svg+xml", include_bytes!("../site/blockly/dropdown-arrow.svg")),
        "foldout-icon.svg" => ("image/svg+xml", include_bytes!("../site/blockly/foldout-icon.svg")),
        "resize-handle.svg" => ("image/svg+xml", include_bytes!("../site/blockly/resize-handle.svg")),
        "handopen.cur" => ("image/x-icon", include_bytes!("../site/blockly/handopen.cur")),
        "handclosed.cur" => ("image/x-icon", include_bytes!("../site/blockly/handclosed.cur")),
        "handdelete.cur" => ("image/x-icon", include_bytes!("../site/blockly/handdelete.cur")),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(CONTENT_TYPE, kind), (CACHE_CONTROL, "public, max-age=86400")], body).into_response()
}

/// Safari only plays video from a server that can send part of a file.
fn ranged(kind: &'static str, body: &'static [u8], headers: &HeaderMap) -> Response {
    let base = [(CONTENT_TYPE, kind), (CACHE_CONTROL, "public, max-age=86400"), (ACCEPT_RANGES, "bytes")];
    let Some(asked) = headers.get(RANGE).and_then(|r| r.to_str().ok()?.strip_prefix("bytes=")) else {
        return (base, body).into_response();
    };
    match part(asked, body.len()) {
        Some((from, to)) => {
            let range = format!("bytes {from}-{to}/{}", body.len());
            (StatusCode::PARTIAL_CONTENT, base, [(CONTENT_RANGE, range)], &body[from..=to]).into_response()
        }
        None => {
            (StatusCode::RANGE_NOT_SATISFIABLE, [(CONTENT_RANGE, format!("bytes */{}", body.len()))]).into_response()
        }
    }
}

/// "0-99", "100-" or "-100" of a file, as its first and last byte.
fn part(asked: &str, size: usize) -> Option<(usize, usize)> {
    let (from, to) = asked.split_once('-')?;
    let (from, to) = match (from.parse::<usize>(), to.parse::<usize>()) {
        (Ok(from), Ok(to)) => (from, to.min(size - 1)),
        (Ok(from), Err(_)) if to.is_empty() => (from, size - 1),
        (Err(_), Ok(last)) if from.is_empty() && last > 0 => (size.saturating_sub(last), size - 1),
        _ => return None,
    };
    (from <= to).then_some((from, to))
}

fn reference() -> String {
    let mut events: Vec<Event> = Parser::new_ext(API, Options::ENABLE_TABLES).collect();
    let mut contents = String::new();
    for i in 0..events.len() {
        match &mut events[i] {
            Event::Start(Tag::Heading { .. }) => {
                let words = events[i + 1..].iter().take_while(|e| !matches!(e, Event::End(TagEnd::Heading(_))));
                let title: String = words
                    .filter_map(|e| if let Event::Text(t) | Event::Code(t) = e { Some(&**t) } else { None })
                    .collect();
                let anchor = slug(&title);
                if let Event::Start(Tag::Heading { level, id, .. }) = &mut events[i] {
                    if *level == HeadingLevel::H2 {
                        contents += &format!("<li><a href=\"#{anchor}\">{title}</a></li>");
                    }
                    *id = Some(anchor.into());
                }
            }
            // The file links to its neighbours in the repository.
            Event::Start(Tag::Link { dest_url, .. }) if dest_url.starts_with("../") => {
                *dest_url = CowStr::from(format!("{SOURCE}{}", &dest_url[3..]));
            }
            _ => {}
        }
    }
    let mut body = String::new();
    html::push_html(&mut body, events.into_iter());
    let body = body.replace("<table>", "<div class=\"scroll\"><table>").replace("</table>", "</table></div>");
    include_str!("../site/api.html").replace("{{contents}}", &contents).replace("{{body}}", &body)
}

/// The same anchors GitHub makes, so links inside the file work in both places.
fn slug(title: &str) -> String {
    let keep = |c: char| match c {
        ' ' => Some('-'),
        c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
        _ => None,
    };
    title.to_lowercase().chars().filter_map(keep).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_files() {
        assert_eq!(part("0-1", 10), Some((0, 1)));
        assert_eq!(part("4-", 10), Some((4, 9)));
        assert_eq!(part("-3", 10), Some((7, 9)));
        assert_eq!(part("0-999", 10), Some((0, 9)));
        for bad in ["10-", "5-2", "-0", "-", "x-1", "0-1,4-5"] {
            assert_eq!(part(bad, 10), None, "{bad}");
        }
    }

    #[test]
    fn every_link_inside_the_docs_goes_somewhere() {
        for (page, name) in [(REFERENCE.as_str(), "api"), (include_str!("../site/guide.html"), "guide")] {
            for link in page.split("href=\"").skip(1).map(|s| s.split('"').next().unwrap()) {
                let (target, anchor) = link.split_once('#').unwrap_or((link, ""));
                let on = match target {
                    "" => page,
                    "/docs/api" => REFERENCE.as_str(),
                    _ => continue,
                };
                assert!(anchor.is_empty() || on.contains(&format!("id=\"{anchor}\"")), "{name}: {link}");
            }
        }
        assert!(!REFERENCE.contains("{{"));
    }
}
