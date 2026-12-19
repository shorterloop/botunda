//! Only static, public application code lives here. The page routes retain
//! their separate session and origin checks.
use axum::{
    Router,
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::get,
};
use std::io::Read;

const VERSION: &str = include_str!("../../frontend/dist/version");

pub fn page(view: &str, title: &str) -> String {
    format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,interactive-widget=resizes-content"><title>{title} · Roundtable</title><link rel="stylesheet" href="/ui/{VERSION}/app.css"><div id="root" data-view="{view}"><noscript>Enable JavaScript to open Roundtable.</noscript></div><script type="module" src="/ui/{VERSION}/app.js"></script></html>"#
    )
}

fn asset(h: HeaderMap, mime: &'static str, data: &'static [u8]) -> Response {
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::VARY, "Accept-Encoding"),
        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
    ];
    let gzip = h
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|s| s.trim() == "gzip"));
    if gzip {
        return (headers, [(header::CONTENT_ENCODING, "gzip")], data).into_response();
    }
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(data)
        .read_to_end(&mut bytes)
        .expect("invalid embedded web asset");
    (headers, bytes).into_response()
}
pub fn routes() -> Router {
    Router::new()
        .route(
            "/ui/licenses",
            get(|| async { include_str!("../../frontend/dist/licenses.md") }),
        )
        .route(
            "/ui/figtree.woff2",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "font/woff2"),
                        (header::CACHE_CONTROL, "public, max-age=86400"),
                    ],
                    include_bytes!("../../frontend/dist/figtree.woff2").as_slice(),
                )
            }),
        )
        .route(
            &format!("/ui/{VERSION}/app.js"),
            get(|h: HeaderMap| async move {
                asset(
                    h,
                    "text/javascript",
                    include_bytes!("../../frontend/dist/app.js.gz"),
                )
            }),
        )
        .route(
            &format!("/ui/{VERSION}/app.css"),
            get(|h: HeaderMap| async move {
                asset(
                    h,
                    "text/css",
                    include_bytes!("../../frontend/dist/app.css.gz"),
                )
            }),
        )
}
