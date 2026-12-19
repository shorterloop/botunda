//! Optional authorization-code sign-in. Use the provider's stable user ID, never a shared email.
use super::*;
use axum::extract::Query;
use std::env;
pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/auth/providers", get(providers))
        .route("/auth/{provider}/start", get(start))
        .route("/auth/{provider}/callback", get(callback))
}
struct Provider {
    client: String,
    secret: String,
    authorize: &'static str,
    token: &'static str,
    profile: &'static str,
    scope: &'static str,
}
fn provider(p: &str) -> Out<Provider> {
    let (authorize, token, profile, scope) = match p {
        "google" => (
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "https://openidconnect.googleapis.com/v1/userinfo",
            "openid profile",
        ),
        "github" => (
            "https://github.com/login/oauth/authorize",
            "https://github.com/login/oauth/access_token",
            "https://api.github.com/user",
            "",
        ),
        _ => return Err(BAD),
    };
    let get = |key: &str| {
        env::var(format!("RT_{}_CLIENT_{key}", p.to_uppercase()))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .ok_or(StatusCode::NOT_FOUND)
    };
    Ok(Provider {
        client: get("ID")?,
        secret: get("SECRET")?,
        authorize,
        token,
        profile,
        scope,
    })
}
async fn providers() -> Json<Vec<&'static str>> {
    Json(
        ["google", "github"]
            .into_iter()
            .filter(|p| provider(p).is_ok())
            .collect(),
    )
}
async fn start(State(d): State<Shared>, Path(p): Path<String>) -> Out<Response> {
    let config = provider(&p)?;
    let verifier = auth::random();
    let mut url = url::Url::parse(config.authorize).unwrap();
    url.query_pairs_mut()
        .append_pair("client_id", &config.client)
        .append_pair("redirect_uri", &format!("{}/auth/{p}/callback", d.origin))
        .append_pair("response_type", "code")
        .append_pair("scope", config.scope)
        .append_pair("state", &auth::digest(&format!("{p}/{verifier}")))
        .append_pair("code_challenge", &auth::digest(&verifier))
        .append_pair("code_challenge_method", "S256");
    Ok((
        [(
            header::SET_COOKIE,
            format!(
                "__Host-verifier={verifier}; Path=/; Max-Age=600; HttpOnly; Secure; SameSite=Lax"
            ),
        )],
        Redirect::to(url.as_str()),
    )
        .into_response())
}
#[derive(Deserialize)]
struct Code {
    code: String,
    state: String,
}
async fn callback(
    State(d): State<Shared>,
    Path(p): Path<String>,
    h: HeaderMap,
    Query(query): Query<Code>,
) -> Out<Response> {
    let c = provider(&p)?;
    let verifier = h
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(';')
                .find_map(|s| s.trim().strip_prefix("__Host-verifier="))
        })
        .ok_or(DENIED)?
        .to_owned();
    if query.state != auth::digest(&format!("{p}/{verifier}")) {
        return Err(DENIED);
    }
    limit(&d.data.lock().unwrap().sql, "social", &p, 300, 300)?;
    let redirect = format!("{}/auth/{p}/callback", d.origin);
    let profile = tokio::task::spawn_blocking(move || -> Out<Value> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .timeout_global(Some(std::time::Duration::from_secs(12)))
            .build()
            .into();
        let token: Value = agent
            .post(c.token)
            .header("Accept", "application/json")
            .send_form([
                ("client_id", c.client),
                ("client_secret", c.secret),
                ("grant_type", "authorization_code".into()),
                ("code", query.code),
                ("redirect_uri", redirect),
                ("code_verifier", verifier),
            ])
            .and_then(|mut r| r.body_mut().read_json())
            .map_err(|_| UNAUTH)?;
        let access = token["access_token"].as_str().ok_or(UNAUTH)?;
        agent
            .get(c.profile)
            .header("User-Agent", "Roundtable")
            .header("Authorization", format!("Bearer {access}"))
            .call()
            .and_then(|mut r| r.body_mut().read_json())
            .map_err(|_| UNAUTH)
    })
    .await
    .map_err(|_| INTERNAL)??;
    let (sub, name) = if p == "google" {
        (
            profile["sub"].as_str().ok_or(UNAUTH)?.to_owned(),
            profile["name"].as_str(),
        )
    } else {
        (
            profile["id"].as_u64().ok_or(UNAUTH)?.to_string(),
            profile["login"].as_str(),
        )
    };
    let subject = format!("{p}:{sub}");
    let mut data = d.data.lock().unwrap();
    let tx = data.sql.transaction().map_err(|_| INTERNAL)?;
    let existing: Option<String> = tx
        .query_row(
            "SELECT member FROM accounts JOIN members ON id=member WHERE subject=? AND disabled=0",
            [&subject],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| INTERNAL)?;
    let id = match existing {
        Some(id) => id,
        None if d.signup => create_account(
            &tx,
            &subject,
            name.and_then(|n| label(n).ok()).unwrap_or("Me"),
            None,
        )?,
        _ => return Err(DENIED),
    };
    let mut res = sign_in(tx, &h, &id)?;
    res.headers_mut().append(
        header::SET_COOKIE,
        "__Host-verifier=; Path=/; Max-Age=0; Secure; HttpOnly; SameSite=Lax"
            .parse()
            .unwrap(),
    );
    *res.body_mut() = axum::body::Body::from(
        "<script>location.replace('/')</script><a href='/'>Continue to Roundtable</a>",
    );
    res.headers_mut()
        .insert(header::CONTENT_TYPE, "text/html".parse().unwrap());
    Ok(res)
}
