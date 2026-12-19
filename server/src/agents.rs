//! Personal Claude routines. The only outbound target is the fixed Anthropic endpoint.
use super::*;
use crate::managed::{Cloud, Trigger};
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::time::Duration;
const CONFLICT: StatusCode = StatusCode::CONFLICT;
pub(super) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS routines(member TEXT PRIMARY KEY REFERENCES members, task TEXT NOT NULL, sealed BLOB NOT NULL, challenge TEXT, deadline INTEGER, status TEXT NOT NULL);";
pub(super) struct Vault(LessSafeKey);
impl Vault {
    pub(super) fn load() -> Option<Self> {
        let raw = std::env::var("RT_AGENT_KEY").ok()?;
        let key = URL_SAFE_NO_PAD
            .decode(raw.trim())
            .expect("invalid RT_AGENT_KEY encoding");
        Some(Self::new(&key))
    }
    fn new(key: &[u8]) -> Self {
        Self(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, key).expect("RT_AGENT_KEY requires 32 bytes"),
        ))
    }
    fn seal(&self, aad: &str, mut bytes: Vec<u8>) -> Out<Vec<u8>> {
        let nonce = rand::random::<[u8; 12]>();
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad.as_bytes()),
                &mut bytes,
            )
            .map_err(|_| INTERNAL)?;
        bytes.extend(nonce);
        Ok(bytes)
    }
    fn open(&self, aad: &str, mut bytes: Vec<u8>) -> Out<String> {
        let split = bytes.len().checked_sub(12).ok_or(INTERNAL)?;
        let nonce = Nonce::try_assume_unique_for_key(&bytes[split..]).map_err(|_| INTERNAL)?;
        bytes.truncate(split);
        let plain = self
            .0
            .open_in_place(nonce, Aad::from(aad.as_bytes()), &mut bytes)
            .map_err(|_| INTERNAL)?;
        String::from_utf8(plain.to_vec()).map_err(|_| INTERNAL)
    }
}
struct Routine {
    task: String,
    challenge: Option<String>,
    status: String,
}
fn current(sql: &Connection, id: &str) -> Out<Option<Routine>> {
    sql.execute(
        "DELETE FROM routines WHERE member=? AND challenge IS NOT NULL AND deadline<=unixepoch()",
        [id],
    )
    .map_err(|_| INTERNAL)?;
    sql.query_row(
        "SELECT task,challenge,status FROM routines WHERE member=?",
        [id],
        |r| {
            Ok(Routine {
                task: r.get(0)?,
                challenge: r.get(1)?,
                status: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(|_| INTERNAL)
}
fn cloud(d: &Directory, room: &Room, id: &str, task: &str) -> Cloud {
    Cloud::new(room.db.clone(), &format!("{}/m/{id}", d.origin), task)
}
fn authorize(data: &Data, h: &HeaderMap, id: &str) -> Out<()> {
    let m = identity(&data.sql, h)?;
    if m.org != 0 || m.id != id {
        return Err(DENIED);
    }
    Ok(())
}
#[derive(Deserialize)]
struct Setup {
    task: String,
    token: String,
}
pub(super) async fn handle(d: Shared, id: String, req: Request) -> Out<Response> {
    let callback = req.uri().path().ends_with("/bridge/cloud/answer");
    let (parts, body) = req.into_parts();
    if !callback {
        authorize(&d.data.lock().unwrap(), &parts.headers, &id)?;
        if parts.method != Method::GET {
            check(&d, &parts.headers)?
        }
    }
    let body = axum::body::to_bytes(body, 16384).await.map_err(|_| BAD)?;
    let mut data = d.data.lock().unwrap();
    if callback {
        if parts.method != Method::POST {
            return Err(BAD);
        }
        let lease = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|v| v.len() == 32 && v.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or(UNAUTH)?;
        let msg: Value = serde_json::from_slice(&body).map_err(|_| BAD)?;
        let routine = current(&data.sql, &id)?.ok_or(UNAUTH)?;
        let room = d.open(&mut data, &id)?;
        let c = cloud(&d, &room, &id, &routine.task);
        return answer(
            &data.sql,
            &id,
            &room,
            &c,
            routine.challenge,
            lease,
            msg["body"].as_str().ok_or(BAD)?,
        );
    }
    authorize(&data, &parts.headers, &id)?;
    let room = d.open(&mut data, &id)?;
    let routine = current(&data.sql, &id)?;
    let mut board = room.db.lock().unwrap();
    let active = board
        .bridges()
        .map_err(|_| INTERNAL)?
        .into_iter()
        .any(|b| b.name == "Claude");
    match parts.method {
        Method::GET => {
            let state = match &routine {
                Some(r) if r.challenge.is_some() => "testing",
                Some(r)
                    if d.vault.is_none()
                        || !board
                            .bridge_matches("Claude", &cloud(&d, &room, &id, &r.task).binding)
                            .map_err(|_| INTERNAL)? =>
                {
                    "unavailable"
                }
                Some(_) => "connected",
                None if active => "local",
                None if d.vault.is_none() => "disabled",
                None => "off",
            };
            Ok(Json(json!({"state":state,"last":routine.map(|r|r.status),"remaining":board.dispatches_remaining().map_err(|_|INTERNAL)?})).into_response())
        }
        Method::DELETE => {
            if let Some(r) = routine {
                if board
                    .bridge_matches("Claude", &cloud(&d, &room, &id, &r.task).binding)
                    .map_err(|_| INTERNAL)?
                {
                    board.set_bridge("Claude", None).map_err(|_| INTERNAL)?
                }
                data.sql
                    .execute("DELETE FROM routines WHERE member=?", [id])
                    .map_err(|_| INTERNAL)?;
            }
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        Method::POST => {
            if active || routine.is_some() {
                return Err(CONFLICT);
            }
            let vault = d.vault.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
            let f: Setup = serde_json::from_slice(&body).map_err(|_| BAD)?;
            let raw = f.task.trim();
            let task = raw
                .strip_prefix("https://api.anthropic.com/v1/claude_code/routines/")
                .and_then(|v| v.strip_suffix("/fire"))
                .unwrap_or(raw);
            let token = f.token.trim().to_owned();
            if token.len() > 1024 {
                return Err(BAD);
            }
            let trigger = Trigger::new(task, token.clone()).map_err(|_| BAD)?;
            personal::limit(&data.sql, "test", &id, 100, 6)?;
            let sealed = vault.seal(&format!("{}/m/{id}/{task}", d.origin), token.into_bytes())?;
            let lease = format!("{:032x}", rand::random::<u128>());
            let digest = auth::digest(&lease);
            data.sql
                .execute(
                    "INSERT INTO routines VALUES(?,?,?,?,unixepoch()+600,'testing')",
                    params![id, task, sealed, digest],
                )
                .map_err(|_| INTERNAL)?;
            let worker = d.clone();
            tokio::task::spawn_blocking(move || {
                let probe = json!({
                    "lease":lease,
                    "question":{"id":0,"body":"Reply exactly PONG"},
                    "quoted_context":[]
                });
                if !trigger.fire(probe) {
                    let _ = worker.data.lock().unwrap().sql.execute(
                        "UPDATE routines SET status='unconfirmed' WHERE member=? AND challenge=?",
                        [id, digest],
                    );
                }
            });
            Ok(StatusCode::ACCEPTED.into_response())
        }
        _ => Err(StatusCode::METHOD_NOT_ALLOWED),
    }
}
fn answer(
    sql: &Connection,
    id: &str,
    room: &Room,
    c: &Cloud,
    challenge: Option<String>,
    lease: &str,
    body: &str,
) -> Out<Response> {
    let mut board = room.db.lock().unwrap();
    if let Some(hash) = challenge {
        if auth::digest(lease) != hash || body.trim() != "PONG" {
            return Err(UNAUTH);
        }
        if board
            .bridges()
            .map_err(|_| INTERNAL)?
            .iter()
            .any(|b| b.name == "Claude")
        {
            return Err(CONFLICT);
        }
        let updated = sql
            .execute(
                "UPDATE routines SET challenge=NULL,status='ready'
             WHERE member=? AND challenge=? AND deadline>unixepoch()",
                params![id, hash],
            )
            .map_err(|_| INTERNAL)?;
        if updated != 1 {
            return Err(UNAUTH);
        }
        board
            .set_bridge("Claude", Some(&c.binding))
            .map_err(|_| INTERNAL)?;
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let entry = board
        .answer("Claude", &c.binding, lease, body)
        .map_err(|_| CONFLICT)?;
    Ok(Json(json!({"id":entry})).into_response())
}

fn dispatch(d: &Directory, id: &str) -> Out<()> {
    let (c, task, sealed) = {
        let mut data = d.data.lock().unwrap();
        let (task, sealed): (String, Vec<u8>) = data
            .sql
            .query_row(
                "SELECT task,sealed FROM routines WHERE member=? AND challenge IS NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| INTERNAL)?;
        let room = d.open(&mut data, id)?;
        (cloud(d, &room, id, &task), task, sealed)
    };
    let token = d
        .vault
        .as_ref()
        .ok_or(INTERNAL)?
        .open(&format!("{}/m/{id}/{task}", d.origin), sealed.clone());
    let trigger = token.and_then(|t| Trigger::new(&task, t).map_err(|_| INTERNAL));
    let status = if let Ok(trigger) = trigger {
        c.tick(|v| trigger.fire(v));
        *c.status.lock().unwrap()
    } else {
        "key unavailable"
    };
    if status != "ready" {
        d.data
            .lock()
            .unwrap()
            .sql
            .execute(
                "UPDATE routines SET status=? WHERE member=? AND sealed=? AND status<>?",
                params![status, id, sealed, status],
            )
            .map_err(|_| INTERNAL)?;
    }
    Ok(())
}
pub(super) fn run(d: &Shared) {
    let weak = Arc::downgrade(d);
    std::thread::spawn(move || {
        while let Some(d) = weak.upgrade() {
            let ids = {
                let data = d.data.lock().unwrap();
                let _ = data.sql.execute(
                    "DELETE FROM routines WHERE challenge IS NOT NULL AND deadline<=unixepoch()",
                    [],
                );
                data.sql
                    .prepare("SELECT member FROM routines WHERE challenge IS NULL")
                    .and_then(|mut q| {
                        q.query_map([], |r| r.get::<_, String>(0))?
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })
                    .unwrap_or_default()
            };
            for id in ids {
                let _ = dispatch(&d, &id);
            }
            drop(d);
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_credentials() {
        let vault = Vault::new(&[5; 32]);
        let mut sealed = vault.seal("room-a/task", b"trigger".to_vec()).unwrap();
        assert!(vault.open("room-b/task", sealed.clone()).is_err());
        assert_eq!(
            vault.open("room-a/task", sealed.clone()).unwrap(),
            "trigger"
        );
        sealed[0] ^= 1;
        assert!(vault.open("room-a/task", sealed).is_err());
    }
    #[test]
    fn requires_fresh_test_before_binding() {
        let sql = Connection::open_in_memory().unwrap();
        sql.execute_batch(super::super::SCHEMA).unwrap();
        sql.execute_batch(SCHEMA).unwrap();
        sql.execute_batch("INSERT INTO organizations VALUES(0,'Personal'); INSERT INTO members(id,org,name,admin) VALUES('a',0,'Me',0);").unwrap();
        let room = Room {
            db: Arc::new(Mutex::new(botunda_core::Board::open(":memory:").unwrap())),
            private: Router::new(),
            public: Router::new(),
        };
        let c = Cloud::new(room.db.clone(), "https://test.example/m/a", "trig_example");
        let hash = auth::digest("lease");
        sql.execute(
            "INSERT INTO routines VALUES('a','trig_example',X'00',?,unixepoch()+600,'testing')",
            [&hash],
        )
        .unwrap();
        let send = |lease, body| answer(&sql, "a", &room, &c, Some(hash.clone()), lease, body);
        assert!(send("wrong", "PONG").is_err());
        assert!(send("lease", "other").is_err());
        assert!(room.db.lock().unwrap().bridges().unwrap().is_empty());
        assert!(send("lease", "PONG").is_ok());
        assert!(
            room.db
                .lock()
                .unwrap()
                .bridge_matches("Claude", &c.binding)
                .unwrap()
        );
        assert!(current(&sql, "a").unwrap().unwrap().challenge.is_none());
        assert!(send("lease", "PONG").is_err());
    }
}
