use super::*;
use std::process::{Child, ChildStdin, Command, Stdio};

struct Client {
    child: Child,
    stdin: ChildStdin,
    inbox: mpsc::Receiver<Value>,
    request: u64,
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Client {
    fn start() -> Result<Self> {
        Self::configured(&[])
    }
    fn configured(disable: &[String]) -> Result<Self> {
        let program = env::var_os("RT_CODEX_BIN").unwrap_or_else(|| "codex".into());
        let mut cmd = Command::new(program);
        cmd.args(["app-server", "--listen", "stdio://"]);
        for setting in [
            "features.apps=false",
            "features.plugins=false",
            "features.hooks=false",
            "features.shell_tool=false",
            "features.multi_agent=false",
            "features.memories=false",
            "features.js_repl=false",
            "features.unified_exec=false",
            "web_search=\"disabled\"",
            "model_provider=\"openai\"",
            "approval_policy=\"never\"",
            "sandbox_mode=\"read-only\"",
        ] {
            cmd.args(["-c", setting]);
        }
        for name in disable {
            if !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return Err("Unsupported MCP server name. Use an isolated Codex profile.".into());
            }
            cmd.arg("-c")
                .arg(format!("mcp_servers.{name}.enabled=false"));
        }
        for key in [
            "RT_BRIDGE_TOKEN",
            "RT_WEB_SECRET",
            "RT_OWNER",
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
            "OPENAI_BASE_URL",
        ] {
            cmd.env_remove(key);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take().unwrap();
        let inbox = reader(child.stdout.take().unwrap());
        let mut client = Self {
            child,
            stdin,
            inbox,
            request: 0,
        };
        client.call(
            "initialize",
            json!({"clientInfo":{"name":"roundtable","version":"0.1.0"}}),
        )?;
        send(&mut client.stdin, json!({"method":"initialized"}))?;
        let account = client.call("account/read", json!({"refreshToken":false}))?;
        if account["account"]["type"] != "chatgpt" {
            return Err(
                "Use codex login with ChatGPT first. API-key sessions are disabled.".into(),
            );
        }
        let cfg = client.call("config/read", json!({}))?;
        let active: Vec<_> = cfg["config"]["mcp_servers"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.iter())
            .filter(|(_, v)| v["enabled"] != false)
            .map(|(name, _)| name.clone())
            .collect();
        if !active.is_empty() {
            if disable.is_empty() {
                drop(client);
                return Self::configured(&active);
            }
            return Err(
                "Active MCP servers detected. Use a dedicated Codex profile with no tools.".into(),
            );
        }
        Ok(client)
    }
    fn receive(&mut self, deadline: Instant) -> Result<Value> {
        loop {
            let item = self.inbox.recv_timeout(
                deadline
                    .checked_duration_since(Instant::now())
                    .ok_or("Codex timed out")?,
            )?;
            if item.get("method").is_some() && item.get("id").is_some() {
                send(
                    &mut self.stdin,
                    json!({"id":item["id"],"error":{"code":-32601,"message":"Interactive requests are unavailable"}}),
                )?;
                continue;
            }
            return Ok(item);
        }
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.request += 1;
        send(
            &mut self.stdin,
            json!({"method":method,"id":self.request,"params":params}),
        )?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let mut item = self.receive(deadline)?;
            if item["id"] == self.request {
                if item.get("error").is_some() {
                    return Err(format!("Codex rejected {method}").into());
                }
                return Ok(item["result"].take());
            }
        }
    }
    fn turn(&mut self, id: &str, job: &Value) -> Result<String> {
        let result = self.call(
            "turn/start",
            json!({"threadId":id,"input":[{"type":"text","text":prompt(job),"text_elements":[]}]}),
        )?;
        let turn = result["turn"]["id"].as_str().ok_or("missing turn id")?;
        let deadline = Instant::now() + Duration::from_secs(210);
        let mut answer = None;
        loop {
            let event = self.receive(deadline)?;
            let p = &event["params"];
            if p["threadId"] != id {
                continue;
            }
            match event["method"].as_str() {
                Some("item/completed")
                    if p["turnId"] == turn
                        && p["item"]["type"] == "agentMessage"
                        && p["item"]["phase"] != "commentary" =>
                {
                    answer = p["item"]["text"].as_str().map(String::from);
                }
                Some("turn/completed") if p["turn"]["id"] == turn => {
                    if p["turn"]["status"] != "completed" {
                        let error = &p["turn"]["error"];
                        return Err(
                            format!("Codex turn failed ({})", error["codexErrorInfo"]).into()
                        );
                    }
                    return answer.ok_or_else(|| "Codex returned no answer".into());
                }
                _ => (),
            }
        }
    }
}
pub fn run(room: Option<Room>) -> Result<()> {
    // Never use the caller's repository as a chat session workspace.
    let path = env::temp_dir().join(format!(
        "roundtable-session-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&path)?;
    let old = env::current_dir()?;
    env::set_current_dir(&path)?;
    let result = session(room);
    env::set_current_dir(old)?;
    let _ = std::fs::remove_dir(path);
    result
}
fn session(room: Option<Room>) -> Result<()> {
    let mut client = Client::start()?;
    eprintln!("Codex app-server ready with ChatGPT authentication.");
    let catalog = client.call("model/list", json!({"includeHidden":false}))?;
    let models = catalog["data"].as_array().ok_or("Missing Codex catalog")?;
    let requested = env::var("RT_CODEX_MODEL").ok();
    let model = models
        .iter()
        .find(|m| {
            requested
                .as_ref()
                .map_or_else(|| m["isDefault"] == true, |name| m["model"] == *name)
        })
        .and_then(|m| m["model"].as_str())
        .ok_or("No matching model in the Codex picker")?;
    eprintln!("Bridge model: {model}");
    if room.is_none() {
        for m in models {
            eprintln!("{}", m["model"])
        }
    }
    let Some(room) = room else { return Ok(()) };
    loop {
        if let Some(job) = room.poll()? {
            let thread=client.call("thread/start",json!({"model":model,"sandbox":"read-only","approvalPolicy":"never","ephemeral":true,
    "baseInstructions":POLICY,"developerInstructions":"Never call tools. Return only your final response to the room."}))?;
            if thread["modelProvider"] != "openai"
                || thread["sandbox"]["type"] != "readOnly"
                || thread["approvalPolicy"] != "never"
            {
                return Err("Unexpected Codex provider or sandbox policy".into());
            }
            let id = thread["thread"]["id"].as_str().ok_or("missing thread")?;
            eprintln!("Answering #{}", job["question"]["id"]);
            let answer = client.turn(id, &job)?;
            if let Err(e) = room.reply(&job, &answer) {
                if env::args().nth(2).as_deref() == Some("--once") {
                    return Err(e);
                }
                eprintln!("Reply declined or expired. Listening for the next mention.");
                continue;
            }
            eprintln!("Posted reply.");
            if env::args().nth(2).as_deref() == Some("--once") {
                return Ok(());
            }
        }
        thread::sleep(Duration::from_secs(4));
    }
}
