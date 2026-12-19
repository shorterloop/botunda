//! Individual accounts reuse private member rooms. Group zero has no admins or invitation route.
use super::*;
use aws_lc_rs::pbkdf2::{self, PBKDF2_HMAC_SHA256};
use std::num::NonZeroU32;
#[path = "identity.rs"]
mod social;
pub(super) const SCHEMA:&str="
INSERT OR IGNORE INTO organizations(id,name) VALUES(0,'Personal');
CREATE TABLE IF NOT EXISTS accounts(subject TEXT PRIMARY KEY, member TEXT UNIQUE REFERENCES members, salt BLOB, verifier BLOB, created INTEGER DEFAULT(unixepoch()));
CREATE TABLE IF NOT EXISTS attempts(kind TEXT, subject TEXT, ts INTEGER DEFAULT(unixepoch()));
CREATE INDEX IF NOT EXISTS attempts_time ON attempts(ts);";

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/signup", post(signup))
        .route("/signin", post(signin))
        .merge(social::routes())
        .layer(axum::extract::DefaultBodyLimit::max(2048))
}

pub(super) fn limit(sql: &Connection, kind: &str, key: &str, total: i64, each: i64) -> Out<()> {
    sql.execute("DELETE FROM attempts WHERE ts<=unixepoch()-3600", [])
        .map_err(|_| INTERNAL)?;
    let over: bool = sql
        .query_row(
            "SELECT count(*)>=? OR coalesce(sum(subject=?),0)>=? FROM attempts WHERE kind=?",
            params![total, key, each, kind],
            |r| r.get(0),
        )
        .map_err(|_| INTERNAL)?;
    if over {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    sql.execute(
        "INSERT INTO attempts(kind,subject) VALUES(?,?)",
        [kind, key],
    )
    .map_err(|_| INTERNAL)?;
    Ok(())
}
#[derive(Deserialize)]
struct Form {
    username: String,
    password: String,
}
async fn signup(State(d): State<Shared>, h: HeaderMap, Json(f): Json<Form>) -> Out<Response> {
    password(d, h, f, true).await
}
async fn signin(State(d): State<Shared>, h: HeaderMap, Json(f): Json<Form>) -> Out<Response> {
    password(d, h, f, false).await
}

async fn password(d: Shared, h: HeaderMap, f: Form, new: bool) -> Out<Response> {
    check(&d, &h)?;
    if new && !d.signup {
        return Err(DENIED);
    }
    let name = f.username.trim().to_ascii_lowercase();
    if !(3..=40).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || f.password.chars().count() < 15
        || f.password.len() > 256
    {
        return Err(BAD);
    }
    let subject = format!("local:{name}");
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let permit = SLOTS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let found: Option<(String, Vec<u8>, Vec<u8>)> = {
        let data = d.data.lock().unwrap();
        limit(
            &data.sql,
            if new { "signup" } else { "signin" },
            &subject,
            if new { 50 } else { 600 },
            15,
        )?;
        data.sql.query_row("SELECT member,salt,verifier FROM accounts JOIN members ON id=member WHERE subject=? AND disabled=0",[&subject],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|_|INTERNAL)?
    };
    let (id, salt, expected) = found.unwrap_or_else(|| {
        (
            String::new(),
            rand::random::<[u8; 16]>().to_vec(),
            vec![0; 32],
        )
    });
    let (salt, hash) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let mut hash = [0; 32];
        let count = NonZeroU32::new(600_000).unwrap();
        if new {
            pbkdf2::derive(
                PBKDF2_HMAC_SHA256,
                count,
                &salt,
                f.password.as_bytes(),
                &mut hash,
            )
        } else {
            pbkdf2::verify(
                PBKDF2_HMAC_SHA256,
                count,
                &salt,
                f.password.as_bytes(),
                &expected,
            )
            .map_err(|_| UNAUTH)?
        }
        Ok::<_, StatusCode>((salt, hash))
    })
    .await
    .map_err(|_| INTERNAL)??;
    let mut data = d.data.lock().unwrap();
    let tx = data.sql.transaction().map_err(|_| INTERNAL)?;
    let id = if new {
        create_account(&tx, &subject, &name, Some((&salt, &hash)))?
    } else if id.is_empty() {
        return Err(UNAUTH);
    } else {
        id
    };
    sign_in(tx, &h, &id)
}

fn create_account(
    sql: &Connection,
    subject: &str,
    name: &str,
    credentials: Option<(&[u8], &[u8])>,
) -> Out<String> {
    let id = auth::random();
    if sql
        .query_row("SELECT count(*)>=250 FROM accounts", [], |r| {
            r.get::<_, bool>(0)
        })
        .map_err(|_| INTERNAL)?
    {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    sql.execute(
        "INSERT INTO members(id,org,name,admin) VALUES(?,0,?,0)",
        params![id, label(name)?],
    )
    .map_err(|_| INTERNAL)?;
    let (salt, verifier) = credentials.unzip();
    if sql
        .execute(
            "INSERT OR IGNORE INTO accounts(subject,member,salt,verifier) VALUES(?,?,?,?)",
            params![subject, id, salt, verifier],
        )
        .map_err(|_| INTERNAL)?
        != 1
    {
        return Err(StatusCode::CONFLICT);
    }
    Ok(id)
}
