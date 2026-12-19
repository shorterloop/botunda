mod auth;
mod bridge;
mod hosted;
mod managed;
mod mcp;
mod members;
mod web;
use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
    routing::get,
};
use rmcp::ServiceExt;
use serde::Deserialize;
use std::{
    env,
    sync::{Arc, Mutex},
};
type Db = Arc<Mutex<botunda_core::Board>>;

fn valid_label(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && !name.eq_ignore_ascii_case("owner")
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

async fn local_only(req: Request, next: Next) -> Response {
    let h = req.headers();
    if h.get(header::HOST).and_then(|v| v.to_str().ok()) != Some("127.0.0.1:3848")
        || h.get(header::ORIGIN)
            .is_some_and(|o| o != "http://127.0.0.1:3848")
        || h.get("sec-fetch-site")
            .is_some_and(|o| o != "same-origin" && o != "none")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut r = next.run(req).await;
    r.headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    r.headers_mut()
        .insert("x-frame-options", "DENY".parse().unwrap());
    r
}
#[derive(Deserialize)]
struct Message {
    kind: String,
    body: String,
    mode: Option<botunda_core::governor::Mode>,
    pasted_from: Option<String>,
    reply_to: Option<i64>,
}
#[derive(Deserialize)]
struct Scope {
    chat: Option<i64>,
}
impl Scope {
    fn run<T>(
        &self,
        db: &Db,
        action: impl FnOnce(&mut botunda_core::Board) -> botunda_core::Result<T>,
    ) -> Result<T, StatusCode> {
        db.lock()
            .unwrap()
            .in_chat(self.chat.unwrap_or(1), action)
            .map_err(|e| match e {
                botunda_core::Error::Invalid(_) => StatusCode::BAD_REQUEST,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            })
    }
}

#[derive(Deserialize)]
struct ChatEdit {
    id: Option<i64>,
    title: Option<String>,
    bots: Vec<String>,
}
async fn chats(State(db): State<Db>) -> Result<Json<Vec<botunda_core::chat::Chat>>, StatusCode> {
    db.lock()
        .unwrap()
        .chats()
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
async fn edit_chat(State(db): State<Db>, Json(c): Json<ChatEdit>) -> Result<Json<i64>, StatusCode> {
    if c.bots.iter().any(|name| !valid_label(name)) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut b = db.lock().unwrap();
    let result = match (c.id, c.title) {
        (Some(id), None) => b.set_bots(id, &c.bots).map(|_| id),
        (None, Some(title)) => b.create_chat(&title, &c.bots),
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    result.map(Json).map_err(|_| StatusCode::BAD_REQUEST)
}

async fn publish(
    State(db): State<Db>,
    Query(scope): Query<Scope>,
    Json(msg): Json<Message>,
) -> Result<StatusCode, StatusCode> {
    scope.run(&db, |board| match (msg.mode, msg.pasted_from.as_deref()) {
        (Some(mode), None) if msg.kind == "question" => {
            board.discuss(mode, &msg.body, msg.reply_to, Default::default())
        }
        (None, None) => board.owner_message(&msg.kind, &msg.body, msg.reply_to),
        (None, Some(label @ ("Claude" | "ChatGPT" | "Gemini"))) if msg.kind == "post" => {
            board.require_invite(label)?;
            board.append(
                &format!("owner pasted from {label}"),
                "post",
                &msg.body,
                msg.reply_to,
            )
        }
        _ => Err(botunda_core::Error::Invalid("invalid message")),
    })?;
    Ok(StatusCode::CREATED)
}
async fn discussion(
    State(db): State<Db>,
    Query(scope): Query<Scope>,
) -> Result<Json<Option<botunda_core::governor::Discussion>>, StatusCode> {
    scope.run(&db, |b| b.discussion()).map(Json)
}
async fn stop_discussion(
    State(db): State<Db>,
    Query(scope): Query<Scope>,
    Json(root): Json<i64>,
) -> Result<StatusCode, StatusCode> {
    scope.run(&db, |b| b.stop_discussion(root))?;
    Ok(StatusCode::NO_CONTENT)
}
async fn handoff(
    State(db): State<Db>,
    Query(scope): Query<Scope>,
) -> Result<Json<Vec<botunda_core::Entry>>, StatusCode> {
    scope.run(&db, |b| b.handoff()).map(Json)
}
async fn recent(
    State(db): State<Db>,
    Query(scope): Query<Scope>,
) -> Result<Json<Vec<botunda_core::Entry>>, StatusCode> {
    scope.run(&db, |b| b.recent()).map(Json)
}
async fn export(
    State(db): State<Db>,
    Query(scope): Query<Scope>,
) -> Result<impl IntoResponse, StatusCode> {
    let text = scope.run(&db, |b| b.markdown())?;
    Ok((
        [(
            header::CONTENT_DISPOSITION,
            "attachment; filename=roundtable.md",
        )],
        text,
    ))
}

fn board_routes(db: Db) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(web::page("board", "Private room")) }),
        )
        .route("/chats", get(chats).post(edit_chat))
        .route("/entries", get(recent).post(publish))
        .route("/discussion", get(discussion).post(stop_discussion))
        .route("/handoff", get(handoff))
        .route("/export", get(export))
        .with_state(db)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "serve".into());
    if !matches!(mode.as_str(), "serve" | "stdio" | "hosted") {
        return Err("usage: roundtable [serve [file] | stdio file participant | hosted]".into());
    }
    let file = if mode == "hosted" {
        let mount = env::var("RAILWAY_VOLUME_MOUNT_PATH")?;
        if !std::path::Path::new(&mount).is_dir() {
            return Err("missing persistent volume".into());
        }
        std::path::Path::new(&mount).join("project.roundtable")
    } else {
        args.next()
            .unwrap_or_else(|| "project.roundtable".into())
            .into()
    };
    let db = Arc::new(Mutex::new(botunda_core::Board::open(file)?));
    if mode == "stdio" {
        let name = args
            .next()
            .filter(|s| valid_label(s))
            .ok_or("provide a participant label")?;
        mcp::Participant { board: db, name }
            .serve(rmcp::transport::stdio())
            .await?
            .waiting()
            .await?;
        return Ok(());
    }
    let (controls, remote) = if let Ok(issuer) = env::var("RT_ISSUER") {
        let (controls, remote) = auth::routes(
            db.clone(),
            issuer,
            mode == "hosted",
            if mode == "hosted" {
                None
            } else {
                env::var("RT_OWNER").ok()
            },
            serde_json::from_str(&env::var("RT_CALLBACKS")?)?,
        );
        (controls, Some(remote))
    } else {
        (
            Router::new().route(
                "/connections",
                get(|| async { Json(serde_json::json!({"clients":[]})) }),
            ),
            None,
        )
    };
    let (mut admin, mut worker) = bridge::routes(db.clone());
    if mode == "hosted" {
        let (control, replies) = managed::routes(db.clone())?;
        admin = admin.merge(control);
        worker = worker.merge(replies);
    }
    let app = board_routes(db).merge(admin).merge(controls);
    if mode == "hosted" {
        let remote = remote.ok_or("hosted mode requires RT_ISSUER")?;
        let (operator, members) = members::routes(
            std::path::PathBuf::from(env::var("RAILWAY_VOLUME_MOUNT_PATH")?),
            env::var("RT_ISSUER")?,
            serde_json::from_str(&env::var("RT_CALLBACKS")?)?,
        )?;
        let app = hosted::owner(
            app.merge(operator),
            env::var("RT_ISSUER")?,
            env::var("RT_WEB_SECRET")?,
        )
        .merge(remote)
        .merge(members)
        .merge(web::routes())
        .merge(worker)
        .route("/health", get(|| async { "ok" }));
        let port = env::var("PORT")?.parse::<u16>()?;
        let host = env::var("RT_BIND").unwrap_or_else(|_| "127.0.0.1".into());
        let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
        axum::serve(listener, app).await?;
        return Ok(());
    }
    let app = app
        .merge(web::routes())
        .merge(worker)
        .layer(axum::middleware::from_fn(local_only));
    let local = tokio::net::TcpListener::bind("127.0.0.1:3848").await?;
    eprintln!("Private board http://127.0.0.1:3848");
    if let Some(remote) = remote {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:3849").await?;
        eprintln!("OAuth + MCP on 127.0.0.1:3849 behind your HTTPS proxy");
        tokio::try_join!(async { axum::serve(listener, remote).await }, async {
            axum::serve(local, app).await
        })?;
    } else {
        axum::serve(local, app).await?
    }
    Ok(())
}
