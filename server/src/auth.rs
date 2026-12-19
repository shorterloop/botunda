//! Single-owner OAuth for a fixed project. Only pre-approved HTTPS callbacks can
//! register. Codes and rotated credentials live in memory and die on restart.
use crate::{Db, mcp::Participant};
use axum::{
    Form, Json, Router,
    extract::{Query, Request, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use url::Url;

#[derive(Clone)]
struct Auth(Arc<Config>);
struct Config {
    origin: String,
    issuer: String,
    hosted: bool,
    owner: Option<[u8; 32]>,
    callbacks: HashMap<String, String>,
    db: Db,
    grants: Mutex<HashMap<String, Grant>>,
    requests: Mutex<HashMap<String, (Instant, u32)>>,
}
struct Grant {
    client: String,
    expires: Instant,
    kind: Kind,
}
enum Kind {
    Pair,
    Code(String, bool),
    Access,
    Refresh,
}

pub(crate) fn digest(value: &str) -> String {
    B64.encode(Sha256::digest(value))
}
pub(crate) fn random() -> String {
    B64.encode(rand::random::<[u8; 32]>())
}
fn issue(store: &mut HashMap<String, Grant>, client: &str, kind: Kind, ttl: u64) -> String {
    let key = random();
    store.insert(
        digest(&key),
        Grant {
            client: client.into(),
            kind,
            expires: Instant::now() + Duration::from_secs(ttl),
        },
    );
    key
}
type Failure = (StatusCode, Json<Value>);
fn invalid() -> Failure {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":"invalid_request"})),
    )
}
fn denied() -> Failure {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":"invalid_grant"})),
    )
}

pub fn routes(
    db: Db,
    issuer: String,
    hosted: bool,
    owner: Option<String>,
    callbacks: HashMap<String, String>,
) -> (Router, Router) {
    assert!(
        owner.as_ref().is_none_or(|s| s.len() >= 32),
        "set a random owner secret of at least 32 bytes"
    );
    let origin = Url::parse(&issuer).expect("invalid issuer");
    assert!(
        origin.scheme() == "https" && origin.origin().ascii_serialization() == issuer,
        "issuer must be an HTTPS origin without trailing slash"
    );
    scoped(db, issuer.clone(), issuer, hosted, owner, callbacks)
}

pub(crate) fn scoped(
    db: Db,
    origin: String,
    issuer: String,
    hosted: bool,
    owner: Option<String>,
    callbacks: HashMap<String, String>,
) -> (Router, Router) {
    assert!(!callbacks.is_empty());
    for (uri, name) in &callbacks {
        let url = Url::parse(uri).expect("invalid callback");
        assert!(
            url.scheme() == "https"
                && url.fragment().is_none()
                && url.query().is_none()
                && url.username().is_empty()
                && url.password().is_none()
        );
        assert!(crate::valid_label(name));
    }
    let state = Auth(Arc::new(Config {
        origin,
        issuer,
        hosted,
        owner: owner.map(|s| Sha256::digest(s).into()),
        callbacks,
        db,
        grants: Mutex::default(),
        requests: Mutex::default(),
    }));
    let local = Router::new()
        .route("/connections", get(connections))
        .route("/pair", post(pair))
        .route("/revoke", post(revoke));
    // Only the private hosted router authenticates a browser against this exact
    // room. Never expose session approval on the public OAuth or local router.
    let local = if hosted {
        local.route("/authorize-session", post(session_approval))
    } else {
        local
    }
    .with_state(state.clone());
    let remote = Router::new()
        .route("/.well-known/oauth-protected-resource/mcp", get(resource))
        .route("/.well-known/oauth-protected-resource", get(resource))
        .route("/.well-known/oauth-authorization-server", get(metadata))
        .route("/register", post(register))
        .route("/authorize", get(consent).post(approve))
        .route("/token", post(token))
        .route("/mcp", axum::routing::any(mcp))
        .with_state(state)
        .layer(axum::middleware::map_response(
            |mut r: Response| async move {
                for (k, v) in [
                    ("cache-control", "no-store"),
                    ("referrer-policy", "same-origin"),
                    (
                        "content-security-policy",
                        "default-src 'none'; frame-ancestors 'none'; base-uri 'none'",
                    ),
                ] {
                    r.headers_mut()
                        .entry(k)
                        .or_insert_with(|| v.parse().unwrap());
                }
                r
            },
        ));
    (local, remote)
}

#[derive(Deserialize)]
struct Connection {
    callback: String,
}

async fn connections(State(a): State<Auth>) -> Json<Value> {
    let grants = a.0.grants.lock().unwrap();
    let mut clients = Vec::new();
    for (callback, label) in &a.0.callbacks {
        let client = digest(callback);
        let connected = grants.values().any(|g| {
            g.client == client
                && g.expires > Instant::now()
                && matches!(g.kind, Kind::Access | Kind::Refresh)
        });
        clients.push(json!({"label":label,"callback":callback,"connected":connected}));
    }
    clients.sort_by(|x, y| x["label"].as_str().cmp(&y["label"].as_str()));
    Json(json!({"endpoint":format!("{}/mcp",a.0.issuer),"clients":clients}))
}

async fn pair(State(a): State<Auth>, Json(c): Json<Connection>) -> Result<Json<Value>, Failure> {
    if !a.0.callbacks.contains_key(&c.callback) {
        return Err(invalid());
    }
    let id = digest(&c.callback);
    let mut grants = a.0.grants.lock().unwrap();
    grants.retain(|_, g| {
        g.expires > Instant::now() && !(g.client == id && matches!(g.kind, Kind::Pair))
    });
    let code = issue(&mut grants, &id, Kind::Pair, 180);
    Ok(Json(json!({"code":code})))
}

async fn revoke(State(a): State<Auth>, Json(c): Json<Connection>) -> StatusCode {
    let id = digest(&c.callback);
    a.0.grants.lock().unwrap().retain(|_, g| g.client != id);
    StatusCode::NO_CONTENT
}

async fn resource(State(a): State<Auth>) -> Json<Value> {
    Json(
        json!({"resource":format!("{}/mcp",a.0.issuer),"authorization_servers":[a.0.issuer],"scopes_supported":["roundtable","offline_access"]}),
    )
}
async fn metadata(State(a): State<Auth>) -> Json<Value> {
    let s = &a.0.issuer;
    Json(
        json!({"issuer":s,"authorization_response_iss_parameter_supported":true,"registration_endpoint":format!("{s}/register"),"authorization_endpoint":format!("{s}/authorize"),"token_endpoint":format!("{s}/token"),
    "token_endpoint_auth_methods_supported":["none"],"code_challenge_methods_supported":["S256"],"response_types_supported":["code"],"grant_types_supported":["authorization_code","refresh_token"],"scopes_supported":["roundtable","offline_access"]}),
    )
}

#[derive(Deserialize)]
struct Registration {
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
}
async fn register(
    State(a): State<Auth>,
    Json(r): Json<Registration>,
) -> Result<impl IntoResponse, Failure> {
    let [uri] = r.redirect_uris.as_slice() else {
        return Err(invalid());
    };
    if !a.0.callbacks.contains_key(uri)
        || r.token_endpoint_auth_method
            .as_deref()
            .is_some_and(|s| s != "none")
    {
        return Err(invalid());
    }
    Ok((
        StatusCode::CREATED,
        Json(
            json!({"client_id":digest(uri),"redirect_uris":[uri],"token_endpoint_auth_method":"none","grant_types":["authorization_code","refresh_token"],"response_types":["code"]}),
        ),
    ))
}

#[derive(Deserialize)]
struct Authorization {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    code_challenge_method: String,
    response_type: String,
    state: Option<String>,
    resource: Option<String>,
    scope: Option<String>,
}
fn validate<'a>(a: &'a Config, q: &Authorization) -> Result<&'a str, Failure> {
    let label = a.callbacks.get(&q.redirect_uri).ok_or_else(invalid)?;
    if q.client_id != digest(&q.redirect_uri)
        || q.response_type != "code"
        || q.code_challenge_method != "S256"
        || !B64.decode(&q.code_challenge).is_ok_and(|v| v.len() == 32)
        || q.resource
            .as_ref()
            .is_some_and(|r| r != &format!("{}/mcp", a.issuer))
        || q.scope.as_ref().is_some_and(|s| {
            s.split_whitespace()
                .any(|v| !matches!(v, "roundtable" | "offline_access"))
        })
    {
        return Err(invalid());
    }
    Ok(label)
}
async fn consent(
    State(a): State<Auth>,
    Query(q): Query<Authorization>,
) -> Result<Response, Failure> {
    let label = validate(&a.0, &q)?;
    let host = Url::parse(&q.redirect_uri).map_err(|_| invalid())?;
    let nonce = random();
    let page = include_str!("consent.html")
        .replace("{{label}}", label)
        .replace("{{host}}", host.host_str().ok_or_else(invalid)?)
        .replace(
            "{{room}}",
            a.0.issuer.strip_prefix(&a.0.origin).ok_or_else(invalid)?,
        )
        .replace("{{hosted}}", if a.0.hosted { "true" } else { "false" })
        .replace(
            "{{duration}}",
            if renewable(&q) {
                "Access can renew until you revoke it."
            } else {
                "Access lasts one hour."
            },
        )
        .replace("{{nonce}}", &nonce);
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'"
    );
    Ok(([(header::CONTENT_SECURITY_POLICY, policy)], Html(page)).into_response())
}

fn renewable(q: &Authorization) -> bool {
    q.scope
        .as_ref()
        .is_none_or(|s| s.split_whitespace().any(|v| v == "offline_access"))
}

#[derive(Deserialize)]
struct Confirmation {
    allow: String,
}

async fn session_approval(
    State(a): State<Auth>,
    Query(q): Query<Authorization>,
    headers: axum::http::HeaderMap,
    Form(form): Form<Confirmation>,
) -> Result<Redirect, Failure> {
    let label = validate(&a.0, &q)?;
    if !a.0.hosted
        || form.allow != label
        || headers.get("origin").and_then(|v| v.to_str().ok()) != Some(&a.0.origin)
    {
        return Err(denied());
    }
    let mut store = a.0.grants.lock().unwrap();
    store.retain(|_, g| g.expires > Instant::now());
    finish(&a.0, q, &mut store)
}
#[derive(Deserialize)]
struct Approval {
    owner: String,
}
async fn approve(
    State(a): State<Auth>,
    Query(q): Query<Authorization>,
    headers: axum::http::HeaderMap,
    Form(form): Form<Approval>,
) -> Result<Redirect, Failure> {
    validate(&a.0, &q)?;
    if headers.get("origin").and_then(|v| v.to_str().ok()) != Some(&a.0.origin) {
        return Err(denied());
    }
    let mut store = a.0.grants.lock().unwrap();
    store.retain(|_, g| g.expires > Instant::now());
    let key = digest(&form.owner);
    let paired = store
        .get(&key)
        .is_some_and(|g| matches!(g.kind, Kind::Pair) && g.client == q.client_id);
    if paired {
        store.remove(&key);
    } else if !a
        .0
        .owner
        .as_ref()
        .is_some_and(|hash| bool::from(hash.ct_eq(&Sha256::digest(form.owner))))
    {
        return Err(denied());
    }
    finish(&a.0, q, &mut store)
}

fn finish(
    config: &Config,
    q: Authorization,
    store: &mut HashMap<String, Grant>,
) -> Result<Redirect, Failure> {
    let renewable = renewable(&q);
    let code = issue(
        store,
        &q.client_id,
        Kind::Code(q.code_challenge, renewable),
        90,
    );
    let mut dest = Url::parse(&q.redirect_uri).map_err(|_| invalid())?;
    dest.query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("iss", &config.issuer);
    if let Some(state) = q.state {
        dest.query_pairs_mut().append_pair("state", &state);
    }
    Ok(Redirect::to(dest.as_str()))
}
#[derive(Deserialize)]
struct Exchange {
    client_id: String,
    grant_type: String,
    code: Option<String>,
    code_verifier: Option<String>,
    redirect_uri: Option<String>,
    refresh_token: Option<String>,
    resource: Option<String>,
}
async fn token(State(a): State<Auth>, Form(t): Form<Exchange>) -> Result<Json<Value>, Failure> {
    if t.resource
        .is_some_and(|r| r != format!("{}/mcp", a.0.issuer))
    {
        return Err(invalid());
    }
    let key = digest(
        match t.grant_type.as_str() {
            "authorization_code" => t.code,
            "refresh_token" => t.refresh_token,
            _ => None,
        }
        .as_deref()
        .ok_or_else(invalid)?,
    );
    let mut store = a.0.grants.lock().unwrap();
    store.retain(|_, g| g.expires > Instant::now());
    let grant = store.get(&key).ok_or_else(denied)?;
    if grant.client != t.client_id {
        return Err(denied());
    }
    let renewable = match &grant.kind {
        Kind::Code(hash, offline)
            if t.grant_type == "authorization_code"
                && t.redirect_uri.is_some_and(|s| digest(&s) == t.client_id)
                && t.code_verifier
                    .is_some_and(|v| (43..=128).contains(&v.len()) && digest(&v) == *hash) =>
        {
            *offline
        }
        Kind::Refresh if t.grant_type == "refresh_token" => true,
        _ => return Err(denied()),
    };
    store.remove(&key);
    let access = issue(&mut store, &t.client_id, Kind::Access, 3600);
    if !renewable {
        return Ok(Json(
            json!({"access_token":access,"token_type":"Bearer","expires_in":3600,"scope":"roundtable"}),
        ));
    }
    let refresh = issue(&mut store, &t.client_id, Kind::Refresh, 604800);
    Ok(Json(
        json!({"access_token":access,"token_type":"Bearer","expires_in":3600,"refresh_token":refresh,"scope":"roundtable offline_access"}),
    ))
}

async fn mcp(State(a): State<Auth>, request: Request) -> Response {
    let client = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .and_then(|token| {
            let grants = a.0.grants.lock().unwrap();
            let g = grants.get(&digest(token))?;
            (matches!(g.kind, Kind::Access) && g.expires > Instant::now()).then(|| g.client.clone())
        });
    let Some((_, label)) =
        a.0.callbacks
            .iter()
            .find(|(uri, _)| client.as_ref() == Some(&digest(uri)))
    else {
        return (
            StatusCode::UNAUTHORIZED,
            [(
                header::WWW_AUTHENTICATE,
                format!(
                    "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource{}/mcp\"",
                    a.0.origin,
                    &a.0.issuer[a.0.origin.len()..]
                ),
            )],
        )
            .into_response();
    };
    {
        let mut requests = a.0.requests.lock().unwrap();
        let window = requests.entry(label.clone()).or_insert((Instant::now(), 0));
        if window.0.elapsed() >= Duration::from_secs(60) {
            *window = (Instant::now(), 0)
        }
        if window.1 >= 120 {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        window.1 += 1;
    }
    let participant = Participant {
        board: a.0.db.clone(),
        name: label.clone(),
    };
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_allowed_hosts([a.0.origin.trim_start_matches("https://").to_string()]);
    let service = StreamableHttpService::new(
        move || Ok(participant.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    service.handle(request).await.into_response()
}
