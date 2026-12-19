use crate::{Db, auth};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes(db: Db) -> (Router, Router) {
    routes_for(db, false)
}
pub fn routes_for(db: Db, personal: bool) -> (Router, Router) {
    let admin = Router::new()
        .route(
            "/bridges",
            get(status).post(configure).layer(axum::Extension(personal)),
        )
        .with_state(db.clone());
    let worker = Router::new()
        .route("/bridge/claim", post(claim))
        .route("/bridge/answer", post(answer))
        .with_state(db)
        .layer(axum::middleware::map_response(
            |mut r: axum::response::Response| async move {
                r.headers_mut()
                    .insert("cache-control", "no-store".parse().unwrap());
                r
            },
        ));
    (admin, worker)
}

type Out = Result<Json<Value>, StatusCode>;
#[derive(Deserialize)]
struct Identity {
    chat_id: Option<i64>,
    #[serde(default)]
    fresh_context: bool,
    name: String,
}
#[derive(Deserialize)]
struct Change {
    name: String,
    enable: bool,
}
#[derive(Deserialize)]
struct Answer {
    name: String,
    lease: String,
    body: String,
}

async fn status(State(db): State<Db>, Query(scope): Query<crate::Scope>) -> Out {
    let list = db
        .lock()
        .unwrap()
        .in_chat(scope.chat.unwrap_or(1), |b| b.bridges())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!(list)))
}
async fn configure(
    axum::Extension(personal): axum::Extension<bool>,
    State(db): State<Db>,
    Json(c): Json<Change>,
) -> Out {
    let token = c.enable.then(auth::random);
    let hash = token.as_deref().map(auth::digest);
    let mut board = db.lock().unwrap();
    if personal
        && board
            .bridges()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .iter()
            .any(|b| b.name == c.name && b.managed)
    {
        return Err(StatusCode::CONFLICT);
    }
    board
        .set_bridge(&c.name, hash.as_deref())
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(Json(json!({"token":token})))
}
fn key(headers: &HeaderMap) -> Result<String, StatusCode> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(auth::digest)
        .ok_or(StatusCode::UNAUTHORIZED)
}
async fn claim(State(db): State<Db>, headers: HeaderMap, Json(c): Json<Identity>) -> Out {
    let hash = key(&headers)?;
    let job = db
        .lock()
        .unwrap()
        .claim_for(
            &c.name,
            &hash,
            if c.name == "Codex" && c.fresh_context {
                None
            } else {
                Some(c.chat_id.unwrap_or(1))
            },
        )
        .map_err(|e| match e {
            botunda_core::Error::Invalid(_) => StatusCode::UNAUTHORIZED,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        })?;
    Ok(Json(json!({"job":job})))
}
async fn answer(State(db): State<Db>, headers: HeaderMap, Json(a): Json<Answer>) -> Out {
    let hash = key(&headers)?;
    let id = db
        .lock()
        .unwrap()
        .answer(&a.name, &hash, &a.lease, &a.body)
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(json!({"id":id})))
}
