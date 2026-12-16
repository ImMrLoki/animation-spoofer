//! The local HTTP server (127.0.0.1 only).
//!
//! Two kinds of caller:
//! * The Studio plugin, on `/plugin/*`. Studio's HttpService sends no Origin
//!   header, so any request that has one (every browser POST does) is refused,
//!   and the plugin must send `X-AnimationSpoofer: plugin`, a custom header a
//!   web page can't add without a CORS preflight, which is never allowed.
//! * The settings page, on `/` and `/ui/api/*`. It needs the random session
//!   token printed in the console link, and any Origin must be our own.
//!
//! The Host header must be 127.0.0.1:<port> or localhost:<port> (blocks DNS
//! rebinding). No response ever carries CORS headers. Secrets are never sent
//! back to either caller.

use crate::config::Config;
use crate::jobs::{self, JobRequest, JobState, Limiter, Runner, SharedJob};
use crate::roblox::{Client, Creator, Endpoints, KeyInfo};
use crate::secrets::{SecretStore, API_KEY, COOKIE};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Method, Request, Response};

const MAX_REQUEST_BODY: u64 = 1024 * 1024;
const UI_HTML: &str = include_str!("ui.html");

pub struct App {
    pub cfg: Mutex<Config>,
    pub cfg_path: Option<PathBuf>,
    pub secrets: Box<dyn SecretStore>,
    pub ep: Endpoints,
    pub token: String,
    pub port: Mutex<u16>,
    pub jobs: Mutex<Vec<(String, SharedJob)>>,
    pub key_info: Mutex<Option<Result<KeyInfo, String>>>,
    pub cookie_user: Mutex<Option<Result<(u64, String), String>>>,
    pub limiter: Mutex<Arc<Limiter>>,
    pub log: fn(&str),
    pub sleep: Option<fn(f64)>,
}

pub fn random_token() -> String {
    let mut r = [0u8; 24];
    getrandom::getrandom(&mut r).expect("random");
    r.iter().map(|b| format!("{b:02x}")).collect()
}

impl App {
    pub fn new(cfg: Config, cfg_path: Option<PathBuf>, secrets: Box<dyn SecretStore>, ep: Endpoints, log: fn(&str)) -> Self {
        let limiter = Arc::new(Limiter::new(cfg.uploads_per_minute));
        let port = cfg.port;
        Self {
            cfg: Mutex::new(cfg),
            cfg_path,
            secrets,
            ep,
            token: random_token(),
            port: Mutex::new(port),
            jobs: Mutex::new(Vec::new()),
            key_info: Mutex::new(None),
            cookie_user: Mutex::new(None),
            limiter: Mutex::new(limiter),
            log,
            sleep: None,
        }
    }

    fn client(&self) -> Client {
        let mut c = Client::new(self.ep.clone(), self.secrets.get(API_KEY), self.secrets.get(COOKIE));
        if let Some(s) = self.sleep {
            c.sleep = s;
        }
        c
    }

    fn save_cfg(&self) -> Result<(), String> {
        match &self.cfg_path {
            Some(p) => self.cfg.lock().unwrap().save(p),
            None => Ok(()),
        }
    }

    fn auth_mode(&self) -> &'static str {
        match (self.secrets.get(API_KEY).is_some(), self.secrets.get(COOKIE).is_some()) {
            (true, true) => "api-key+cookie",
            (true, false) => "api-key",
            (false, true) => "cookie",
            (false, false) => "none",
        }
    }

    fn refresh_key_info(&self) {
        let info = if self.secrets.get(API_KEY).is_some() { Some(self.client().introspect_key()) } else { None };
        *self.key_info.lock().unwrap() = info;
    }

    fn refresh_cookie_user(&self) {
        let info = if self.secrets.get(COOKIE).is_some() { Some(self.client().cookie_user()) } else { None };
        *self.cookie_user.lock().unwrap() = info;
    }

    /// Whose account "my account" means.
    fn my_user_id(&self, client: &Client) -> Result<u64, String> {
        if let Some(id) = self.cfg.lock().unwrap().user_id_override {
            return Ok(id);
        }
        if client.has_key() {
            if self.key_info.lock().unwrap().is_none() {
                self.refresh_key_info();
            }
            if let Some(Ok(KeyInfo { user_id: Some(id), .. })) = &*self.key_info.lock().unwrap() {
                return Ok(*id);
            }
            return Err("Couldn't read your user id from the API key. Enter your user id in the app's settings.".into());
        }
        if self.cookie_user.lock().unwrap().is_none() {
            self.refresh_cookie_user();
        }
        match &*self.cookie_user.lock().unwrap() {
            Some(Ok((id, _))) => Ok(*id),
            Some(Err(e)) => Err(e.clone()),
            None => Err("no API key or cookie saved".into()),
        }
    }

    fn state_json(&self) -> Value {
        let cfg = self.cfg.lock().unwrap().clone();
        let key_info = self.key_info.lock().unwrap().clone();
        let cookie_user = self.cookie_user.lock().unwrap().clone();
        json!({
            "app": "AnimationSpoofer",
            "version": env!("CARGO_PKG_VERSION"),
            "rightsAccepted": cfg.rights_accepted,
            "hasKey": self.secrets.get(API_KEY).is_some(),
            "hasCookie": self.secrets.get(COOKIE).is_some(),
            "keyInfo": match &key_info { Some(Ok(k)) => json!({"userId": k.user_id, "name": k.name, "scopes": k.scopes}), _ => Value::Null },
            "keyError": match &key_info { Some(Err(e)) => json!(e), _ => Value::Null },
            "cookieUser": match &cookie_user { Some(Ok((id, name))) => json!({"id": id, "name": name}), _ => Value::Null },
            "cookieError": match &cookie_user { Some(Err(e)) => json!(e), _ => Value::Null },
            "settings": {
                "uploadsPerMinute": cfg.uploads_per_minute,
                "workers": cfg.workers,
                "userIdOverride": cfg.user_id_override,
                "port": *self.port.lock().unwrap(),
            },
        })
    }

    fn start_job(self: &Arc<Self>, req: JobRequest) -> Result<String, (u16, String)> {
        if !self.cfg.lock().unwrap().rights_accepted {
            return Err((412, "Open the Animation Spoofer app and read and accept the notice first.".into()));
        }
        let plan = req.plan().map_err(|e| (400, e))?;
        {
            let jobs = self.jobs.lock().unwrap();
            if jobs.iter().any(|(_, j)| j.lock().unwrap().state == "running") {
                return Err((409, "A spoof is already running. Wait for it to finish.".into()));
            }
        }
        let client = self.client();
        if !client.has_key() && !client.has_cookie() {
            return Err((412, "Save an Open Cloud API key in the Animation Spoofer app first.".into()));
        }
        let creator = match plan.group {
            Some(g) => Creator::Group(g),
            None => Creator::User(self.my_user_id(&client).map_err(|e| (412, e))?),
        };
        let id = jobs::new_job_id();
        let job: SharedJob = Arc::new(Mutex::new(JobState {
            id: id.clone(),
            state: "running".into(),
            total: plan.ids.len(),
            finished: 0,
            error: None,
            results: Vec::new(),
            map: HashMap::new(),
        }));
        {
            let mut jobs = self.jobs.lock().unwrap();
            jobs.push((id.clone(), job.clone()));
            let len = jobs.len();
            if len > 20 {
                jobs.drain(0..len - 20);
            }
        }
        let cfg = self.cfg.lock().unwrap().clone();
        (self.log)(&format!(
            "Spoof started: {} id(s) to {}",
            plan.ids.len(),
            match creator { Creator::User(u) => format!("user {u}"), Creator::Group(g) => format!("group {g}") }
        ));
        let runner = Runner {
            client: Arc::new(client),
            creator,
            plan,
            limiter: self.limiter.lock().unwrap().clone(),
            workers: cfg.workers as usize,
            log: self.log,
        };
        let log = self.log;
        std::thread::spawn(move || {
            runner.run(job.clone());
            let j = job.lock().unwrap();
            log(&format!("Spoof finished: {} uploaded, {} not.", j.map.len(), j.total - j.map.len()));
        });
        Ok(id)
    }

    fn find_job(&self, id: &str) -> Option<JobState> {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, j)| j.lock().unwrap().clone())
    }
}

// ---- HTTP plumbing ------------------------------------------------------------

fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn h(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

type Reply = (u16, &'static str, Vec<u8>);

fn json_reply(status: u16, v: Value) -> Reply {
    (status, "application/json; charset=utf-8", v.to_string().into_bytes())
}

fn err(status: u16, msg: &str) -> Reply {
    json_reply(status, json!({ "error": msg }))
}

fn read_body(req: &mut Request) -> Result<Value, Reply> {
    let mut buf = Vec::new();
    req.as_reader()
        .take(MAX_REQUEST_BODY + 1)
        .read_to_end(&mut buf)
        .map_err(|_| err(400, "could not read body"))?;
    if buf.len() as u64 > MAX_REQUEST_BODY {
        return Err(err(413, "request too large"));
    }
    serde_json::from_slice(&buf).map_err(|_| err(400, "body is not valid JSON"))
}

fn eq_const(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn host_ok(app: &App, req: &Request) -> bool {
    let port = *app.port.lock().unwrap();
    match header(req, "Host") {
        Some(host) => host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}"),
        None => false,
    }
}

/// Handles one request and returns (status, content type, body).
pub fn route(app: &Arc<App>, req: &mut Request) -> Reply {
    if !host_ok(app, req) {
        return err(403, "bad host");
    }
    let method = req.method().clone();
    let full_url = req.url().to_string();
    let (path, query) = full_url.split_once('?').unwrap_or((&full_url, ""));
    let path = path.to_string();
    let query = query.to_string();

    if method == Method::Options {
        return err(403, "cross-origin requests are not allowed");
    }

    if let Some(rest) = path.strip_prefix("/plugin/") {
        // Studio sends no Origin. Browsers always do on POST, so refuse it.
        if header(req, "Origin").is_some() {
            return err(403, "requests from web pages are not allowed");
        }
        if header(req, "X-AnimationSpoofer") != Some("plugin") {
            return err(403, "missing plugin header");
        }
        return match (method, rest) {
            (Method::Get, "status") => {
                let s = app.state_json();
                let mode = app.auth_mode();
                let accepted = s["rightsAccepted"].as_bool() == Some(true);
                let ready = accepted && mode != "none";
                let message = if !accepted {
                    "Open the Animation Spoofer app and accept the notice."
                } else if mode == "none" {
                    "Save an Open Cloud API key in the Animation Spoofer app."
                } else {
                    "Ready."
                };
                json_reply(200, json!({
                    "app": "AnimationSpoofer",
                    "version": env!("CARGO_PKG_VERSION"),
                    "ready": ready,
                    "auth": mode,
                    "rightsAccepted": accepted,
                    "message": message,
                }))
            }
            (Method::Post, "jobs") => {
                let body = match read_body(req) { Ok(b) => b, Err(r) => return r };
                let jr: JobRequest = match serde_json::from_value(body) {
                    Ok(j) => j,
                    Err(e) => return err(400, &format!("bad job request: {e}")),
                };
                match app.start_job(jr) {
                    Ok(id) => json_reply(200, json!({ "jobId": id })),
                    Err((code, msg)) => err(code, &msg),
                }
            }
            (Method::Get, r) if r.starts_with("jobs/") => match app.find_job(&r[5..]) {
                Some(j) => json_reply(200, serde_json::to_value(j).unwrap()),
                None => err(404, "no such job"),
            },
            _ => err(404, "not found"),
        };
    }

    // ---- settings page ----
    let own_origin = format!("http://127.0.0.1:{}", *app.port.lock().unwrap());
    if let Some(origin) = header(req, "Origin") {
        if origin != own_origin {
            return err(403, "wrong origin");
        }
    }

    if path == "/" && method == Method::Get {
        let token_ok = query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .any(|(k, v)| k == "t" && eq_const(v, &app.token));
        if !token_ok {
            return (403, "text/plain; charset=utf-8", b"Open the link shown in the Animation Spoofer window.".to_vec());
        }
        return (200, "text/html; charset=utf-8", UI_HTML.as_bytes().to_vec());
    }

    let Some(rest) = path.strip_prefix("/ui/api/") else {
        return err(404, "not found");
    };
    match header(req, "X-Session-Token") {
        Some(t) if eq_const(t, &app.token) => {}
        _ => return err(403, "missing session token"),
    }
    let rest = rest.to_string();
    match (method, rest.as_str()) {
        (Method::Get, "state") => json_reply(200, app.state_json()),
        (Method::Get, "jobs") => {
            let jobs: Vec<Value> = app
                .jobs
                .lock()
                .unwrap()
                .iter()
                .rev()
                .map(|(_, j)| serde_json::to_value(&*j.lock().unwrap()).unwrap())
                .collect();
            json_reply(200, json!({ "jobs": jobs }))
        }
        (Method::Post, "rights") => {
            let body = match read_body(req) { Ok(b) => b, Err(r) => return r };
            app.cfg.lock().unwrap().rights_accepted = body["accept"].as_bool() == Some(true);
            if let Err(e) = app.save_cfg() {
                return err(500, &e);
            }
            json_reply(200, app.state_json())
        }
        (Method::Post, "key") => {
            let body = match read_body(req) { Ok(b) => b, Err(r) => return r };
            let key = body["key"].as_str().unwrap_or("").trim().to_string();
            if key.is_empty() || key.len() > 2000 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return err(400, "That doesn't look like an API key.");
            }
            if let Err(e) = app.secrets.set(API_KEY, &key) {
                return err(500, &e);
            }
            app.refresh_key_info();
            (app.log)("API key saved to Windows Credential Manager.");
            json_reply(200, app.state_json())
        }
        (Method::Post, "key/delete") => {
            if let Err(e) = app.secrets.delete(API_KEY) {
                return err(500, &e);
            }
            *app.key_info.lock().unwrap() = None;
            (app.log)("API key removed.");
            json_reply(200, app.state_json())
        }
        (Method::Post, "key/check") => {
            app.refresh_key_info();
            json_reply(200, app.state_json())
        }
        (Method::Post, "cookie") => {
            let body = match read_body(req) { Ok(b) => b, Err(r) => return r };
            let mut cookie = body["cookie"].as_str().unwrap_or("").trim().to_string();
            if let Some(c) = cookie.strip_prefix(".ROBLOSECURITY=") {
                cookie = c.to_string();
            }
            if cookie.is_empty() || cookie.len() > 2500 || cookie.chars().any(|c| c.is_whitespace() || c.is_control() || c == ';') {
                return err(400, "That doesn't look like a .ROBLOSECURITY cookie.");
            }
            if let Err(e) = app.secrets.set(COOKIE, &cookie) {
                return err(500, &e);
            }
            app.refresh_cookie_user();
            (app.log)("Cookie saved to Windows Credential Manager.");
            json_reply(200, app.state_json())
        }
        (Method::Post, "cookie/delete") => {
            if let Err(e) = app.secrets.delete(COOKIE) {
                return err(500, &e);
            }
            *app.cookie_user.lock().unwrap() = None;
            (app.log)("Cookie removed.");
            json_reply(200, app.state_json())
        }
        (Method::Post, "settings") => {
            let body = match read_body(req) { Ok(b) => b, Err(r) => return r };
            {
                let mut cfg = app.cfg.lock().unwrap();
                if let Some(n) = body["uploadsPerMinute"].as_u64() {
                    cfg.uploads_per_minute = n.min(10_000) as u32;
                }
                if let Some(n) = body["workers"].as_u64() {
                    cfg.workers = n.min(100) as u32;
                }
                match &body["userIdOverride"] {
                    Value::Null => cfg.user_id_override = None,
                    Value::String(s) if s.trim().is_empty() => cfg.user_id_override = None,
                    Value::String(s) => match jobs::parse_id(s) {
                        Some(id) => cfg.user_id_override = Some(id),
                        None => return err(400, "user id must be a number"),
                    },
                    Value::Number(n) => cfg.user_id_override = n.as_u64().filter(|&n| n > 0),
                    _ => {}
                }
                cfg.clamp();
                *app.limiter.lock().unwrap() = Arc::new(Limiter::new(cfg.uploads_per_minute));
            }
            if let Err(e) = app.save_cfg() {
                return err(500, &e);
            }
            json_reply(200, app.state_json())
        }
        _ => err(404, "not found"),
    }
}

pub fn respond(app: &Arc<App>, mut req: Request) {
    let (status, ctype, body) = route(app, &mut req);
    let mut resp = Response::from_data(body)
        .with_status_code(status)
        .with_header(h("Content-Type", ctype))
        .with_header(h("Cache-Control", "no-store"))
        .with_header(h("X-Content-Type-Options", "nosniff"))
        .with_header(h("X-Frame-Options", "DENY"))
        .with_header(h("Referrer-Policy", "no-referrer"));
    if ctype.starts_with("text/html") {
        resp = resp.with_header(h(
            "Content-Security-Policy",
            "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ));
    }
    let _ = req.respond(resp);
}

pub fn serve(app: Arc<App>, server: tiny_http::Server) {
    for req in server.incoming_requests() {
        let app = app.clone();
        std::thread::spawn(move || respond(&app, req));
    }
}
