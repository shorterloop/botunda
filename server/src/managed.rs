//! One operator-provisioned cloud task per isolated hosted room.
use crate::{Db, auth};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const NAME: &str = "Claude";
type Error = StatusCode;
type Response = Result<Json<Value>, Error>;
#[derive(Clone)]
pub(crate) struct Cloud {
    db: Db,
    pub(crate) binding: String,
    task_id: String,
    pub(crate) status: Arc<Mutex<&'static str>>,
}

pub(crate) struct Trigger {
    endpoint: String,
    token: String,
    agent: ureq::Agent,
}
impl Trigger {
    pub(crate) fn new(id: &str, token: String) -> Result<Self, &'static str> {
        if !id.starts_with("trig_")
            || !(10..=100).contains(&id.len())
            || !id[5..].bytes().all(|b| b.is_ascii_alphanumeric())
            || token.len() < 20
            || !token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err("invalid Claude task ID or trigger secret");
        }
        Ok(Self {
            endpoint: format!("https://api.anthropic.com/v1/claude_code/routines/{id}/fire"),
            token,
            agent: ureq::Agent::config_builder()
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(15)))
                .build()
                .into(),
        })
    }

    pub(crate) fn fire(&self, payload: Value) -> bool {
        // Never log provider errors, headers, session URLs or room content.
        self.agent
            .post(&self.endpoint)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("anthropic-beta", "experimental-cc-routine-2026-04-01")
            .header("anthropic-version", "2023-06-01")
            .send_json(json!({"text":payload.to_string()}))
            .is_ok_and(|r| r.status().is_success())
    }
}

impl Cloud {
    pub(crate) fn new(db: Db, origin: &str, id: &str) -> Self {
        // ':' cannot occur in the base64url digest of a local bridge key.
        let binding = format!("managed:{}", auth::digest(&format!("{origin}/{id}")));
        Self {
            db,
            binding,
            task_id: id.to_owned(),
            status: Arc::new(Mutex::new("ready")),
        }
    }

    pub(crate) fn tick(&self, fire: impl FnOnce(Value) -> bool) {
        let job = {
            let mut board = self.db.lock().unwrap();
            if !matches!(board.bridge_matches(NAME, &self.binding), Ok(true)) {
                return;
            }
            board.claim(NAME, &self.binding)
        };
        // Release SQLite before waiting on a network call. Never replay a
        // possibly accepted request after a timeout.
        let state = match job {
            Ok(Some(job)) if fire(serde_json::to_value(&job).unwrap()) => "sent",
            Ok(Some(_)) => "unconfirmed",
            Ok(None) => return,
            Err(_) => "storage error",
        };
        *self.status.lock().unwrap() = state;
    }
}

pub fn routes(db: Db) -> Result<(Router, Router), Box<dyn std::error::Error>> {
    let (id, token) = match (
        env::var("RT_CLAUDE_TASK_ID"),
        env::var("RT_CLAUDE_TRIGGER_TOKEN"),
    ) {
        (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => {
            let setup = Router::new().route(
                "/managed",
                get(|| async { Json(json!({"configured":false})) }),
            );
            return Ok((setup, Router::new()));
        }
        (Ok(id), Ok(token)) => (id, token),
        _ => return Err("configure both Claude task ID and trigger secret".into()),
    };
    let trigger = Trigger::new(&id, token)?;
    let cloud = Cloud::new(db, &env::var("RT_ISSUER")?, &id);
    let worker = cloud.clone();
    thread::Builder::new()
        .name("managed-claude".into())
        .spawn(move || {
            loop {
                worker.tick(|v| trigger.fire(v));
                thread::sleep(Duration::from_secs(4));
            }
        })?;
    Ok((
        Router::new()
            .route("/managed", get(status).post(enable))
            .with_state(cloud.clone()),
        Router::new()
            .route("/bridge/cloud/answer", post(answer))
            .with_state(cloud),
    ))
}

async fn status(State(c): State<Cloud>) -> Response {
    let board = c.db.lock().unwrap();
    let enabled = board
        .bridge_matches(NAME, &c.binding)
        .map_err(|_| Error::INTERNAL_SERVER_ERROR)?;
    let remaining = board
        .dispatches_remaining()
        .map_err(|_| Error::INTERNAL_SERVER_ERROR)?;
    Ok(Json(
        json!({"task":c.task_id,"enabled":enabled,"remaining":remaining,"last":*c.status.lock().unwrap()}),
    ))
}

async fn enable(State(c): State<Cloud>, Json(input): Json<Value>) -> Response {
    if input != json!({"enable":"Claude","task":c.task_id}) {
        return Err(Error::BAD_REQUEST);
    }
    let mut board = c.db.lock().unwrap();
    if board
        .bridges()
        .map_err(|_| Error::INTERNAL_SERVER_ERROR)?
        .iter()
        .any(|b| b.name == NAME)
    {
        return Err(Error::CONFLICT);
    }
    board
        .set_bridge(NAME, Some(&c.binding))
        .map_err(|_| Error::INTERNAL_SERVER_ERROR)?;
    *c.status.lock().unwrap() = "ready";
    Ok(Json(json!({"enabled":true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    body: String,
}
async fn answer(State(c): State<Cloud>, headers: HeaderMap, Json(reply): Json<Reply>) -> Response {
    let lease = headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(Error::UNAUTHORIZED)?;
    let id =
        c.db.lock()
            .unwrap()
            .answer(NAME, &c.binding, lease, &reply.body)
            .map_err(|_| Error::CONFLICT)?;
    Ok(Json(json!({"id":id})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use botunda_core::Board;

    fn room(origin: &str) -> Cloud {
        Cloud::new(
            Arc::new(Mutex::new(Board::open(":memory:").unwrap())),
            origin,
            "trig_12345",
        )
    }

    async fn start(c: &Cloud) {
        let _ = enable(
            State(c.clone()),
            Json(json!({"enable":"Claude","task":c.task_id})),
        )
        .await
        .unwrap();
    }

    fn ask(c: &Cloud) -> Value {
        c.db.lock()
            .unwrap()
            .owner_message("question", "@Claude test", None)
            .unwrap();
        let mut payload = Value::Null;
        c.tick(|v| {
            payload = v;
            true
        });
        payload
    }

    async fn reply(c: &Cloud, job: &Value, text: &str) -> Response {
        let mut h = HeaderMap::new();
        h.insert(
            "authorization",
            format!("Bearer {}", job["lease"].as_str().unwrap())
                .parse()
                .unwrap(),
        );
        answer(
            State(c.clone()),
            h,
            Json(Reply {
                body: text.to_owned(),
            }),
        )
        .await
    }

    #[tokio::test]
    async fn scoped_one_shot_delivery() {
        let a = room("https://a.example");
        let b = room("https://b.example");
        assert!(ask(&a).is_null());
        start(&a).await;
        start(&b).await;
        assert!(
            enable(
                State(a.clone()),
                Json(json!({"enable":"Claude","task":a.task_id}))
            )
            .await
            .is_err()
        );
        let job = ask(&a);
        assert_eq!(job["question"]["id"], 2);
        assert!(!job.to_string().contains(&a.binding));
        let other = ask(&b);
        assert!(reply(&b, &job, "bad").await.is_err());
        assert!(reply(&a, &other, "bad").await.is_err());
        a.tick(|_| panic!("duplicate"));
        let id = reply(&a, &job, "yes").await.unwrap().0;
        assert_eq!(reply(&a, &job, "yes").await.unwrap().0, id);
        assert!(reply(&a, &job, "no").await.is_err());
        b.db.lock().unwrap().set_bridge(NAME, None).unwrap();
        start(&b).await;
        assert!(reply(&b, &other, "late").await.is_err());
    }

    #[tokio::test]
    async fn cap_survives_reconnect_and_task_rebinding_requires_consent() {
        let c = room("https://a.example");
        start(&c).await;
        for _ in 0..6 {
            let job = ask(&c);
            assert!(reply(&c, &job, "answer").await.is_ok());
        }
        c.db.lock().unwrap().set_bridge(NAME, None).unwrap();
        start(&c).await;
        assert!(ask(&c).is_null());
        assert_eq!(status(State(c.clone())).await.unwrap().0["remaining"], 0);
        let changed = Cloud::new(c.db.clone(), "https://a.example", "trig_changed");
        assert_eq!(status(State(changed)).await.unwrap().0["enabled"], false);
    }

    #[tokio::test]
    async fn rejected_dispatch_is_not_replayed() {
        let c = room("https://a.example");
        start(&c).await;
        c.db.lock()
            .unwrap()
            .owner_message("post", "@Claude hello", None)
            .unwrap();
        c.tick(|_| false);
        c.tick(|_| panic!("replayed"));
        assert_eq!(*c.status.lock().unwrap(), "unconfirmed");
        assert!(Trigger::new("trig_foo/../../other", "x".repeat(32)).is_err());
    }

    #[test]
    fn wire_format_and_redirect_refusal() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut t = Trigger::new("trig_example", "x".repeat(32)).unwrap();
        assert_eq!(
            t.endpoint,
            "https://api.anthropic.com/v1/claude_code/routines/trig_example/fire"
        );
        t.endpoint = format!("http://{}/fire", listener.local_addr().unwrap());
        let client = thread::spawn(move || t.fire(json!({"question":"hello"})));
        let (mut stream, _) = listener.accept().unwrap();
        let mut r = BufReader::new(&stream);
        let mut headers = String::new();
        loop {
            let len = r.read_line(&mut headers).unwrap();
            assert!(len > 0);
            if len == 2 {
                break;
            }
        }
        let headers = headers.to_ascii_lowercase();
        assert!(headers.contains("authorization: bearer xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"));
        assert!(headers.contains("anthropic-beta: experimental-cc-routine-2026-04-01"));
        let size = headers
            .lines()
            .find_map(|s| s.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut data = vec![0; size];
        r.read_exact(&mut data).unwrap();
        let envelope: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(envelope["text"], json!({"question":"hello"}).to_string());
        stream
            .write_all(
                b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /wrong\r\nContent-Length: 0\r\n\r\n",
            )
            .unwrap();
        assert!(!client.join().unwrap());
    }
}
