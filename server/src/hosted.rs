//! Explicit hosted mode. Browser sessions and MCP credentials are independent.
use axum::{
    Form, Router,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::post,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

pub(crate) const COOKIE: &str = "__Host-rt";
struct Access {
    issuer: String,
    password: [u8; 32],
    sessions: Mutex<HashMap<String, Instant>>,
}

#[derive(Deserialize)]
struct Login {
    password: String,
}

async fn login(State(a): State<Arc<Access>>, Form(data): Form<Login>) -> Response {
    if !bool::from(a.password.ct_eq(&Sha256::digest(data.password.trim()))) {
        return (
            StatusCode::UNAUTHORIZED,
            Html(crate::web::page("wrong", "Room password")),
        )
            .into_response();
    }
    let id = crate::auth::random();
    let mut sessions = a.sessions.lock().unwrap();
    sessions.retain(|_, expiry| *expiry > Instant::now());
    if sessions.len() >= 32 {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    sessions.insert(id.clone(), Instant::now() + Duration::from_secs(43200));
    (
        [(
            header::SET_COOKIE,
            format!("{COOKIE}={id}; Path=/; Max-Age=43200; Secure; HttpOnly; SameSite=Strict"),
        )],
        Redirect::to("/"),
    )
        .into_response()
}

async fn protect(State(a): State<Arc<Access>>, req: Request, next: Next) -> Response {
    if req.method() != Method::GET
        && req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            != Some(a.issuer.as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let path = req.uri().path();
    if path == "/login" {
        return next.run(req).await;
    }
    let id = req
        .headers()
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|cookies| {
            cookies
                .split(';')
                .find_map(|s| s.trim().strip_prefix("__Host-rt="))
        });
    let authorized = id.is_some_and(|s| {
        a.sessions
            .lock()
            .unwrap()
            .get(s)
            .is_some_and(|expiry| *expiry > Instant::now())
    });
    if !authorized {
        if path == "/" && req.method() == Method::GET {
            if std::env::var("RT_PUBLIC_SIGNUP").as_deref() == Ok("1")
                && req.uri().query() != Some("operator")
            {
                return Html(crate::web::page("personal", "Create your account")).into_response();
            }
            return Html(crate::web::page("operator", "Room password")).into_response();
        }
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if path == "/logout" && req.method() == Method::POST {
        a.sessions.lock().unwrap().remove(id.unwrap());
        return (
            [(
                header::SET_COOKIE,
                "__Host-rt=; Path=/; Max-Age=0; Secure; HttpOnly; SameSite=Strict",
            )],
            Redirect::to("/"),
        )
            .into_response();
    }
    next.run(req).await
}

pub fn owner(app: Router, issuer: String, password: String) -> Router {
    assert!(
        password.trim().len() >= 32,
        "set a random RT_WEB_SECRET with at least 32 bytes"
    );
    let a = Arc::new(Access {
        issuer,
        password: Sha256::digest(password.trim()).into(),
        sessions: Mutex::default(),
    });
    let auth = Router::new()
        .route("/login", post(login))
        .route("/logout", post(|| async { StatusCode::UNAUTHORIZED }))
        .with_state(a.clone());
    secure(
        app.merge(auth)
            .layer(middleware::from_fn_with_state(a, protect)),
    )
}

pub fn secure(app: Router) -> Router {
    app.layer(middleware::map_response(|mut res:Response|async move{
            for (key,value) in [("cache-control","no-store"),("x-frame-options","DENY"),("referrer-policy","same-origin"),("x-content-type-options","nosniff"),("content-security-policy","default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'")]{
                res.headers_mut().entry(key).or_insert_with(||value.parse().unwrap());
            }
            res
        }))
}
