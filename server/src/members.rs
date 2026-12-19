//! One organization directory and a separate SQLite board per membership.
//! The operator provisions organizations. Organization roles never authorize room access.
use crate::{auth, board_routes, bridge, hosted};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{any, get, post},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tower::ServiceExt;

#[path = "agents.rs"]
mod agents;
#[path = "personal.rs"]
mod personal;
type Shared = Arc<Directory>;
type Out<T = Json<Value>> = Result<T, StatusCode>;
const DENIED: StatusCode = StatusCode::FORBIDDEN;
const BAD: StatusCode = StatusCode::BAD_REQUEST;
const UNAUTH: StatusCode = StatusCode::UNAUTHORIZED;
const INTERNAL: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;
use hosted::COOKIE;

struct Directory {
    origin: String,
    mount: PathBuf,
    callbacks: HashMap<String, String>,
    data: Mutex<Data>,
    vault: Option<agents::Vault>,
    signup: bool,
}
struct Data {
    sql: Connection,
    rooms: HashMap<String, Room>,
}
#[derive(Clone)]
struct Room {
    db: crate::Db,
    private: Router,
    public: Router,
}

const SCHEMA: &str = "
PRAGMA foreign_keys=ON;
PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS organizations(
 id INTEGER PRIMARY KEY, name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS members(
 id TEXT PRIMARY KEY, org INTEGER NOT NULL REFERENCES organizations,
 name TEXT NOT NULL, admin INTEGER NOT NULL CHECK(admin IN (0,1)),
 key_hash TEXT UNIQUE, invite_hash TEXT UNIQUE, until INTEGER,
 disabled INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS roster ON members(org,disabled);
CREATE TABLE IF NOT EXISTS sessions(
 hash TEXT PRIMARY KEY, member TEXT NOT NULL REFERENCES members, expires INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS member_sessions ON sessions(member);
";

pub fn routes(
    mount: PathBuf,
    origin: String,
    callbacks: HashMap<String, String>,
) -> rusqlite::Result<(Router, Router)> {
    let sql = Connection::open(mount.join("organizations.db"))?;
    sql.execute_batch(SCHEMA)?;
    sql.execute_batch(personal::SCHEMA)?;
    sql.execute_batch(agents::SCHEMA)?;
    let directory = Arc::new(Directory {
        origin,
        mount,
        callbacks,
        signup: std::env::var("RT_PUBLIC_SIGNUP").as_deref() == Ok("1"),
        vault: agents::Vault::load(),
        data: Mutex::new(Data {
            sql,
            rooms: HashMap::new(),
        }),
    });
    if directory.vault.is_some() {
        agents::run(&directory);
    }
    let operator = Router::new()
        .route("/organizations", post(create))
        .with_state(directory.clone());
    let app = personal::routes()
        .route(
            "/members",
            get(|| async { Html(crate::web::page("members", "Member access")) }),
        )
        .route("/members/claim", post(claim))
        .route("/members/login", post(login))
        .route("/members/me", get(me))
        .route("/members/logout", post(logout))
        .route("/members/invite", post(invite))
        .route("/members/remove", post(remove))
        .route("/members/rotate", post(rotate))
        .route("/m/{id}/", any(room))
        .route("/m/{id}/{*rest}", any(room))
        .route(
            "/.well-known/oauth-protected-resource/m/{id}/mcp",
            get(discover),
        )
        .route(
            "/.well-known/oauth-authorization-server/m/{id}",
            get(discover),
        )
        .with_state(directory);
    Ok((operator, hosted::secure(app)))
}

fn label(s: &str) -> Out<&str> {
    let s = s.trim();
    if s.is_empty() || s.len() > 80 || s.chars().any(char::is_control) {
        Err(BAD)
    } else {
        Ok(s)
    }
}
fn check(d: &Directory, h: &HeaderMap) -> Out<()> {
    if h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) != Some(d.origin.as_str()) {
        return Err(DENIED);
    }
    Ok(())
}
fn session(h: &HeaderMap) -> Out<String> {
    h.get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.split(';')
                .find_map(|v| v.trim().strip_prefix("__Host-rt="))
        })
        .map(auth::digest)
        .ok_or(UNAUTH)
}
struct Member {
    id: String,
    org: i64,
    admin: bool,
    name: String,
    organization: String,
}
fn identity(sql: &Connection, h: &HeaderMap) -> Out<Member> {
    sql.query_row(
        "SELECT m.id,m.org,m.admin,m.name,o.name FROM sessions s
        JOIN members m ON m.id=s.member JOIN organizations o ON m.org=o.id
        WHERE s.hash=? AND s.expires>unixepoch() AND m.disabled=0",
        [session(h)?],
        |r| {
            Ok(Member {
                id: r.get(0)?,
                org: r.get(1)?,
                admin: r.get(2)?,
                name: r.get(3)?,
                organization: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(|_| INTERNAL)?
    .ok_or(UNAUTH)
}

#[derive(Deserialize)]
struct NewOrg {
    organization: String,
    name: String,
}
#[derive(Deserialize)]
struct Invite {
    name: String,
}
#[derive(Deserialize)]
struct Credential {
    key: String,
}
#[derive(Deserialize)]
struct Target {
    id: String,
}

fn issue(sql: &Connection, org: i64, name: &str, admin: bool) -> Out {
    let code = auth::random();
    sql.execute(
        "INSERT INTO members(id,org,name,admin,invite_hash,until)
        VALUES(?,?,?,?,?,unixepoch()+86400)",
        params![
            auth::random(),
            org,
            label(name)?,
            admin,
            auth::digest(&code)
        ],
    )
    .map_err(|_| INTERNAL)?;
    Ok(Json(json!({"invitation":code})))
}

async fn create(State(d): State<Shared>, Json(form): Json<NewOrg>) -> Out {
    let mut data = d.data.lock().unwrap();
    let tx = data.sql.transaction().map_err(|_| INTERNAL)?;
    tx.execute(
        "INSERT INTO organizations(name) VALUES(?)",
        [label(&form.organization)?],
    )
    .map_err(|_| INTERNAL)?;
    let invitation = issue(&tx, tx.last_insert_rowid(), &form.name, true)?;
    tx.commit().map_err(|_| INTERNAL)?;
    Ok(invitation)
}

async fn invite(State(d): State<Shared>, h: HeaderMap, Json(form): Json<Invite>) -> Out {
    check(&d, &h)?;
    let data = d.data.lock().unwrap();
    let member = identity(&data.sql, &h)?;
    if !member.admin {
        return Err(DENIED);
    }
    issue(&data.sql, member.org, &form.name, false)
}

// The inviter never receives a member's sign-in key.
async fn claim(State(d): State<Shared>, h: HeaderMap, Json(form): Json<Credential>) -> Out {
    check(&d, &h)?;
    let key = auth::random();
    let data = d.data.lock().unwrap();
    let changed = data
        .sql
        .execute(
            "UPDATE members SET key_hash=?,invite_hash=NULL,until=NULL
        WHERE invite_hash=? AND until>unixepoch() AND disabled=0 AND key_hash IS NULL",
            params![auth::digest(&key), auth::digest(form.key.trim())],
        )
        .map_err(|_| INTERNAL)?;
    if changed != 1 {
        return Err(UNAUTH);
    }
    Ok(Json(json!({"key":key})))
}

async fn login(
    State(d): State<Shared>,
    h: HeaderMap,
    Json(form): Json<Credential>,
) -> Out<Response> {
    check(&d, &h)?;
    let mut data = d.data.lock().unwrap();
    let tx = data.sql.transaction().map_err(|_| INTERNAL)?;
    let id: String = tx
        .query_row(
            "SELECT id FROM members WHERE key_hash=? AND disabled=0",
            [auth::digest(form.key.trim())],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| INTERNAL)?
        .ok_or(UNAUTH)?;
    sign_in(tx, &h, &id)
}

fn sign_in(tx: rusqlite::Transaction<'_>, h: &HeaderMap, id: &str) -> Out<Response> {
    tx.execute("DELETE FROM sessions WHERE expires<=unixepoch()", [])
        .map_err(|_| INTERNAL)?;
    if let Ok(old) = session(h) {
        tx.execute("DELETE FROM sessions WHERE hash=?", [old])
            .map_err(|_| INTERNAL)?;
    }
    tx.execute(
        "DELETE FROM sessions WHERE member=? AND rowid NOT IN
        (SELECT rowid FROM sessions WHERE member=?1 ORDER BY rowid DESC LIMIT 7)",
        [id],
    )
    .map_err(|_| INTERNAL)?;
    let token = auth::random();
    tx.execute(
        "INSERT INTO sessions VALUES(?,?,unixepoch()+43200)",
        params![auth::digest(&token), id],
    )
    .map_err(|_| INTERNAL)?;
    tx.commit().map_err(|_| INTERNAL)?;
    Ok((
        [(
            header::SET_COOKIE,
            format!("{COOKIE}={token}; Path=/; Max-Age=43200; Secure; HttpOnly; SameSite=Strict"),
        )],
        Json(json!({"room":format!("/m/{id}/")})),
    )
        .into_response())
}

async fn logout(State(d): State<Shared>, h: HeaderMap) -> Out<Response> {
    check(&d, &h)?;
    d.data
        .lock()
        .unwrap()
        .sql
        .execute("DELETE FROM sessions WHERE hash=?", [session(&h)?])
        .map_err(|_| INTERNAL)?;
    Ok((
        [(
            header::SET_COOKIE,
            format!("{COOKIE}=; Path=/; Max-Age=0; Secure; HttpOnly; SameSite=Strict"),
        )],
        StatusCode::NO_CONTENT,
    )
        .into_response())
}

async fn rotate(State(d): State<Shared>, h: HeaderMap, Json(form): Json<Credential>) -> Out {
    check(&d, &h)?;
    let key = auth::random();
    let mut data = d.data.lock().unwrap();
    let tx = data.sql.transaction().map_err(|_| INTERNAL)?;
    let m = identity(&tx, &h)?;
    if tx
        .execute(
            "UPDATE members SET key_hash=? WHERE id=? AND key_hash=?",
            params![auth::digest(&key), m.id, auth::digest(form.key.trim())],
        )
        .map_err(|_| INTERNAL)?
        != 1
    {
        return Err(DENIED);
    }
    tx.execute(
        "DELETE FROM sessions WHERE member=? AND hash<>?",
        params![m.id, session(&h)?],
    )
    .map_err(|_| INTERNAL)?;
    tx.commit().map_err(|_| INTERNAL)?;
    Ok(Json(json!({"key":key})))
}

async fn me(State(d): State<Shared>, h: HeaderMap) -> Out {
    let data = d.data.lock().unwrap();
    let m = identity(&data.sql, &h)?;
    if m.org == 0 {
        return Ok(Json(
            json!({"name":m.name,"personal":true,"room":format!("/m/{}/",m.id)}),
        ));
    }
    let mut roster = Vec::new();
    if m.admin {
        let mut query = data
            .sql
            .prepare(
                "SELECT id,name,CASE WHEN key_hash IS NOT NULL THEN 'Active'
            WHEN until>unixepoch() THEN 'Invited' ELSE 'Expired' END
            FROM members WHERE org=? AND disabled=0 AND admin=0 ORDER BY name",
            )
            .map_err(|_| INTERNAL)?;
        let rows=query.query_map([m.org],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"status":r.get::<_,String>(2)?}))).map_err(|_|INTERNAL)?;
        for row in rows {
            roster.push(row.map_err(|_| INTERNAL)?)
        }
    }
    Ok(Json(
        json!({"name":m.name,"organization":m.organization,"admin":m.admin,
        "room":format!("/m/{}/",m.id),"members":roster}),
    ))
}

async fn remove(
    State(d): State<Shared>,
    h: HeaderMap,
    Json(form): Json<Target>,
) -> Out<StatusCode> {
    check(&d, &h)?;
    let mut data = d.data.lock().unwrap();
    let tx = data.sql.transaction().map_err(|_| INTERNAL)?;
    let m = identity(&tx, &h)?;
    if !m.admin {
        return Err(DENIED);
    }
    if tx
        .execute(
            "UPDATE members SET disabled=1,key_hash=NULL,invite_hash=NULL
        WHERE id=? AND org=? AND admin=0 AND disabled=0",
            params![form.id, m.org],
        )
        .map_err(|_| INTERNAL)?
        != 1
    {
        return Err(DENIED);
    }
    tx.execute("DELETE FROM sessions WHERE member=?", [&form.id])
        .map_err(|_| INTERNAL)?;
    tx.commit().map_err(|_| INTERNAL)?;
    data.rooms.remove(&form.id);
    Ok(StatusCode::NO_CONTENT)
}

impl Directory {
    fn open(&self, data: &mut Data, id: &str) -> Out<Room> {
        // Only use a server-issued ID from the directory as a filename.
        if id.len() != 43
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(StatusCode::NOT_FOUND);
        }
        let active: bool = data
            .sql
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM members
            WHERE id=? AND disabled=0 AND (key_hash IS NOT NULL OR org=0))",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| INTERNAL)?;
        if !active {
            return Err(StatusCode::NOT_FOUND);
        }
        if let Some(r) = data.rooms.get(id) {
            return Ok(r.clone());
        }
        let board = botunda_core::Board::open(self.mount.join(format!("member-{id}.roundtable")))
            .map_err(|_| INTERNAL)?;
        let db = Arc::new(Mutex::new(board));
        let issuer = format!("{}/m/{id}", self.origin);
        let (controls, remote) = auth::scoped(
            db.clone(),
            self.origin.clone(),
            issuer,
            true,
            None,
            self.callbacks.clone(),
        );
        let (admin, worker) = bridge::routes_for(db.clone(), true);
        // A deployment-wide Claude task is never inherited by a member.
        let private = board_routes(db.clone()).merge(controls).merge(admin);
        let public = remote.merge(worker);
        let room = Room {
            db,
            private,
            public,
        };
        data.rooms.insert(id.into(), room.clone());
        Ok(room)
    }
}

async fn discover(
    State(d): State<Shared>,
    Path(id): Path<String>,
    mut req: Request,
) -> Out<Response> {
    let public = d.open(&mut d.data.lock().unwrap(), &id)?.public;
    *req.uri_mut() = if req.uri().path().ends_with("/mcp") {
        "/.well-known/oauth-protected-resource/mcp"
    } else {
        "/.well-known/oauth-authorization-server"
    }
    .parse()
    .unwrap();
    Ok(public.oneshot(req).await.unwrap())
}

async fn room(State(d): State<Shared>, mut req: Request) -> Out<Response> {
    let (id, tail) = req
        .uri()
        .path()
        .strip_prefix("/m/")
        .and_then(|s| s.split_once('/'))
        .ok_or(BAD)?;
    let path = format!("/{tail}");
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    if matches!(tail, "cloud" | "bridge/cloud/answer") {
        let id = id.to_owned();
        return agents::handle(d, id, req).await;
    }
    let router = {
        let mut data = d.data.lock().unwrap();
        let routes = d.open(&mut data, id)?;
        // External clients can only reach the independently authenticated OAuth
        // and worker routers. A browser cookie never substitutes for a bearer.
        if matches!(
            tail,
            "authorize" | "token" | "register" | "mcp" | "bridge/claim" | "bridge/answer"
        ) || tail.starts_with(".well-known/")
        {
            routes.public
        } else {
            if req.method() != Method::GET {
                check(&d, req.headers())?
            }
            if !identity(&data.sql, req.headers()).is_ok_and(|m| m.id == id) {
                if tail.is_empty() && req.method() == Method::GET {
                    return Ok(
                        Redirect::to(if d.signup { "/" } else { "/members" }).into_response()
                    );
                }
                return Err(UNAUTH);
            }
            routes.private
        }
    };
    *req.uri_mut() = format!("{path}{query}").parse().map_err(|_| BAD)?;
    Ok(router.oneshot(req).await.unwrap())
}
