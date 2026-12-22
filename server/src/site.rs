//! The documentation: a guide to bots written for the web, and docs/API.md as a page beside it.

use crate::Hall;
use axum::{
    Router,
    http::header::CONTENT_TYPE,
    response::{Html, IntoResponse},
    routing::get,
};
use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};
use std::sync::{Arc, LazyLock};

const API: &str = include_str!("../../docs/API.md");
const SOURCE: &str = "https://github.com/phin-tech/robosport-rally/blob/main/";
static REFERENCE: LazyLock<String> = LazyLock::new(reference);

pub fn routes() -> Router<Arc<Hall>> {
    let file = |kind: &'static str, body: &'static [u8]| get(move || async move { ([(CONTENT_TYPE, kind)], body) });
    let markdown = || async { ([(CONTENT_TYPE, "text/markdown; charset=utf-8")], API).into_response() };
    Router::new()
        .route("/docs", get(|| async { Html(include_str!("../site/guide.html")) }))
        .route("/docs/api", get(|| async { Html(REFERENCE.as_str()) }))
        .route("/docs/api.md", get(markdown))
        .route("/docs/site.css", file("text/css", include_bytes!("../site/site.css")))
        .route("/docs/viewer.js", file("text/javascript", include_bytes!("../site/viewer.js")))
        .route("/docs/sample.json", file("application/json", include_bytes!("../site/sample.json")))
        .route("/docs/bold.ttf", file("font/ttf", include_bytes!("../../game/assets/fonts/BarlowCondensed-Bold.ttf")))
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
