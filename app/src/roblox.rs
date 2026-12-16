//! Talks to Roblox. Every request that carries the API key or the cookie goes
//! through `Client::send`, which refuses any host that isn't *.roblox.com
//! (see urlguard.rs) and never follows redirects.
//!
//! The download-then-upload flow is adapted from kartFr/Asset-Reuploader
//! (GPL-3.0): asset delivery with a `Roblox-Place-Id` (asset permission is per
//! universe), trying the creator's own places when no given place works, and
//! uploading through the Assets API because `ide/publish/UploadNewAnimation`
//! was removed.

use crate::urlguard;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;

pub const ANIMATION_TYPE_ID: i64 = 24;
const MAX_BODY: u64 = 25 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub apis: String,
    pub assetdelivery: String,
    pub economy: String,
    pub games: String,
    pub users: String,
}

impl Endpoints {
    pub fn roblox() -> Self {
        Self {
            apis: "https://apis.roblox.com".into(),
            assetdelivery: "https://assetdelivery.roblox.com".into(),
            economy: "https://economy.roblox.com".into(),
            games: "https://games.roblox.com".into(),
            users: "https://users.roblox.com".into(),
        }
    }

    #[cfg(test)]
    pub fn all(base: &str) -> Self {
        Self {
            apis: base.into(),
            assetdelivery: base.into(),
            economy: base.into(),
            games: base.into(),
            users: base.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    ApiKey,
    Cookie,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Auth {
    None,
    ApiKey,
    Cookie,
    /// The key travels in the JSON body (key introspection).
    KeyInBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Creator {
    User(u64),
    Group(u64),
}

pub struct Resp {
    pub status: u16,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

#[derive(Clone, Debug, Default)]
pub struct KeyInfo {
    pub user_id: Option<u64>,
    pub name: Option<String>,
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub name: Option<String>,
    pub type_id: Option<i64>,
    pub creator: Option<Creator>,
}

#[derive(Debug)]
pub struct Located {
    pub url: String,
    pub type_id: Option<i64>,
}

pub struct Client {
    pub ep: Endpoints,
    api_key: Option<String>,
    cookie: Option<String>,
    csrf: Mutex<String>,
    agent: ureq::Agent,
    cdn_agent: ureq::Agent,
    /// Seconds to sleep; tests swap this for a no-op.
    pub sleep: fn(f64),
}

fn real_sleep(secs: f64) {
    std::thread::sleep(Duration::from_secs_f64(secs.max(0.0)));
}

impl Client {
    pub fn new(ep: Endpoints, api_key: Option<String>, cookie: Option<String>) -> Self {
        let ua = concat!("AnimationSpoofer/", env!("CARGO_PKG_VERSION"));
        Self {
            ep,
            api_key: api_key.filter(|k| !k.trim().is_empty()).map(|k| k.trim().to_string()),
            cookie: cookie.filter(|c| !c.trim().is_empty()).map(|c| c.trim().to_string()),
            csrf: Mutex::new(String::new()),
            agent: ureq::AgentBuilder::new()
                .redirects(0)
                .timeout(Duration::from_secs(60))
                .user_agent(ua)
                .build(),
            cdn_agent: ureq::AgentBuilder::new()
                .redirects(3)
                .timeout(Duration::from_secs(60))
                .user_agent(ua)
                .build(),
            sleep: real_sleep,
        }
    }

    pub fn has_key(&self) -> bool {
        self.api_key.is_some()
    }
    pub fn has_cookie(&self) -> bool {
        self.cookie.is_some()
    }

    /// Removes any secret from a message before it is shown or logged.
    pub fn redact(&self, msg: &str) -> String {
        let mut out = msg.to_string();
        for secret in [&self.api_key, &self.cookie].into_iter().flatten() {
            if secret.len() >= 8 {
                out = out.replace(secret.as_str(), "[redacted]");
            }
        }
        if let Some(i) = out.find("_|WARNING:-DO-NOT-SHARE-THIS") {
            out.truncate(i);
            out.push_str("[redacted]");
        }
        out
    }

    /// One HTTP request. Attaches auth only for *.roblox.com.
    fn send_once(
        &self,
        method: &str,
        url: &str,
        auth: Auth,
        headers: &[(&str, String)],
        body: Option<&[u8]>,
    ) -> Result<Resp, String> {
        if auth != Auth::None && !urlguard::may_send_credentials(url) {
            return Err(format!("refused to send credentials to a non-Roblox address: {url}"));
        }
        let mut req = self.agent.request(method, url);
        for (k, v) in headers {
            req = req.set(k, v);
        }
        match auth {
            Auth::ApiKey => {
                let key = self.api_key.as_deref().ok_or("no API key saved")?;
                req = req.set("x-api-key", key);
            }
            Auth::Cookie => {
                let cookie = self.cookie.as_deref().ok_or("no cookie saved")?;
                req = req.set("Cookie", &format!(".ROBLOSECURITY={cookie}"));
                let token = self.csrf.lock().unwrap().clone();
                if !token.is_empty() {
                    req = req.set("x-csrf-token", &token);
                }
            }
            Auth::None | Auth::KeyInBody => {}
        }
        let result = match body {
            Some(b) => req.send_bytes(b),
            None => req.call(),
        };
        let resp = match result {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(t)) => return Err(self.redact(&format!("network error: {t}"))),
        };
        let status = resp.status();
        let headers = resp
            .headers_names()
            .into_iter()
            .filter_map(|n| resp.header(&n).map(|v| (n.clone(), v.to_string())))
            .collect();
        let mut buf = Vec::new();
        resp.into_reader()
            .take(MAX_BODY)
            .read_to_end(&mut buf)
            .map_err(|e| format!("network error: {e}"))?;
        Ok(Resp { status, headers, body: buf })
    }

    /// Request with retries: waits out 429s, refreshes the CSRF token for
    /// cookie requests, and retries network errors twice.
    fn send(
        &self,
        method: &str,
        url: &str,
        auth: Auth,
        headers: &[(&str, String)],
        body: Option<&[u8]>,
    ) -> Result<Resp, String> {
        let mut net_errors = 0;
        let mut rate_waits = 0;
        let mut csrf_tries = 0;
        loop {
            // The token this try sends. Workers share one token, so another upload may refresh it while this one is
            // in flight; comparing against what THIS request sent (not the shared value now) is what tells a stale
            // token from one Roblox really refused.
            let sent = self.csrf.lock().unwrap().clone();
            let resp = match self.send_once(method, url, auth, headers, body) {
                Ok(r) => r,
                Err(e) if e.starts_with("network error") && net_errors < 2 => {
                    net_errors += 1;
                    (self.sleep)(2.0);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if resp.status == 429 && rate_waits < 6 {
                rate_waits += 1;
                (self.sleep)(rate_limit_wait(&resp));
                continue;
            }
            if auth == Auth::Cookie && resp.status == 403 && csrf_tries < 3 {
                let fresh = resp.header("x-csrf-token").map(str::to_string);
                let mut cur = self.csrf.lock().unwrap();
                let retry = match fresh {
                    // Roblox handed out a token other than the one sent: keep it and try again.
                    Some(token) if token != sent => {
                        *cur = token;
                        true
                    }
                    // No new token, but another worker refreshed it meanwhile: try again with that one.
                    None => *cur != sent,
                    // Roblox refused the very token it gave out: a real failure.
                    Some(_) => false,
                };
                drop(cur);
                if retry {
                    csrf_tries += 1;
                    continue;
                }
            }
            return Ok(resp);
        }
    }

    // ---- account checks -------------------------------------------------

    /// Reads the API key's owner and scopes.
    pub fn introspect_key(&self) -> Result<KeyInfo, String> {
        let key = self.api_key.as_deref().ok_or("no API key saved")?;
        let url = format!("{}/api-keys/v1/introspect", self.ep.apis);
        let body = json!({ "apiKey": key }).to_string();
        let resp = self.send(
            "POST",
            &url,
            Auth::KeyInBody,
            &[("Content-Type", "application/json".into())],
            Some(body.as_bytes()),
        )?;
        if !resp.ok() {
            return Err(self.error_text("Roblox did not accept the API key", &resp));
        }
        let v = resp.json().unwrap_or(Value::Null);
        let mut scopes = Vec::new();
        if let Some(arr) = v.get("scopes").and_then(Value::as_array) {
            for s in arr {
                let name = s.get("name").and_then(Value::as_str).unwrap_or("?");
                let ops: Vec<&str> = s
                    .get("operations")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                scopes.push(format!("{name}:{}", ops.join("+")));
            }
        }
        Ok(KeyInfo {
            user_id: as_u64(v.get("authorizedUserId")),
            name: v.get("name").and_then(Value::as_str).map(str::to_string),
            scopes,
        })
    }

    /// The user id and name the cookie belongs to.
    pub fn cookie_user(&self) -> Result<(u64, String), String> {
        let url = format!("{}/v1/users/authenticated", self.ep.users);
        let resp = self.send("GET", &url, Auth::Cookie, &[], None)?;
        if !resp.ok() {
            return Err(self.error_text("Roblox did not accept the cookie", &resp));
        }
        let v = resp.json().unwrap_or(Value::Null);
        let id = as_u64(v.get("id")).ok_or("Roblox returned no user id")?;
        let name = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        Ok((id, name))
    }

    // ---- reading assets (no credentials) ----------------------------------

    /// Public asset details: name, type and creator. Best effort.
    pub fn asset_details(&self, id: u64) -> Option<Details> {
        let url = format!("{}/v2/assets/{id}/details", self.ep.economy);
        let resp = self.send("GET", &url, Auth::None, &[], None).ok()?;
        if !resp.ok() {
            return None;
        }
        let v = resp.json()?;
        let creator = v.get("Creator").and_then(|c| {
            let id = as_u64(c.get("CreatorTargetId"))?;
            match c.get("CreatorType").and_then(Value::as_str)? {
                "Group" => Some(Creator::Group(id)),
                "User" => Some(Creator::User(id)),
                _ => None,
            }
        });
        Some(Details {
            name: v.get("Name").and_then(Value::as_str).map(str::to_string),
            type_id: v.get("AssetTypeId").and_then(Value::as_i64),
            creator,
        })
    }

    /// Root place ids of a creator's public experiences (used as extra places
    /// to try when downloading, like upstream does).
    pub fn creator_places(&self, creator: Creator) -> Vec<u64> {
        let url = match creator {
            Creator::User(id) => format!("{}/v2/users/{id}/games?limit=50&sortOrder=Asc", self.ep.games),
            Creator::Group(id) => format!("{}/v2/groups/{id}/gamesV2?limit=100&sortOrder=Asc", self.ep.games),
        };
        let Ok(resp) = self.send("GET", &url, Auth::None, &[], None) else { return vec![] };
        let Some(v) = resp.json() else { return vec![] };
        v.get("data")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| as_u64(g.get("rootPlace").and_then(|p| p.get("id"))))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Asks Roblox where the animation's file is.
    pub fn locate(&self, id: u64, place: Option<u64>, via: Via) -> Result<Located, String> {
        let mut headers: Vec<(&str, String)> = vec![("Accept", "application/json".into())];
        if let Some(p) = place {
            headers.push(("Roblox-Place-Id", p.to_string()));
        }
        match via {
            Via::ApiKey => {
                headers.push(("AssetType", "Animation".into()));
                let url = format!("{}/asset-delivery-api/v1/assetId/{id}", self.ep.apis);
                let resp = self.send("GET", &url, Auth::ApiKey, &headers, None)?;
                let v = resp.json().unwrap_or(Value::Null);
                if let Some(loc) = v.get("location").and_then(Value::as_str) {
                    return Ok(Located { url: loc.to_string(), type_id: v.get("assetTypeId").and_then(Value::as_i64) });
                }
                Err(self.error_text("asset delivery (API key) gave no file", &resp))
            }
            Via::Cookie => {
                headers.push(("Content-Type", "application/json".into()));
                // Studio's user agent: asset delivery only honours the place
                // context for Studio-style requests (same as upstream).
                headers.push(("User-Agent", "RobloxStudio/WinInet".into()));
                let url = format!("{}/v2/assets/batch", self.ep.assetdelivery);
                let body = json!([{ "assetId": id, "requestId": "0", "assetType": "Animation" }]).to_string();
                let resp = self.send("POST", &url, Auth::Cookie, &headers, Some(body.as_bytes()))?;
                if !resp.ok() {
                    return Err(self.error_text("asset delivery (cookie) failed", &resp));
                }
                let v = resp.json().unwrap_or(Value::Null);
                let item = v.get(0).cloned().unwrap_or(Value::Null);
                if let Some(loc) = item
                    .get("locations")
                    .and_then(|l| l.get(0))
                    .and_then(|l| l.get("location"))
                    .and_then(Value::as_str)
                {
                    return Ok(Located { url: loc.to_string(), type_id: item.get("assetTypeId").and_then(Value::as_i64) });
                }
                let msg = item
                    .get("errors")
                    .and_then(|e| e.get(0))
                    .and_then(|e| e.get("Message").or_else(|| e.get("message")))
                    .and_then(Value::as_str)
                    .unwrap_or("no file location returned");
                Err(self.redact(&format!("asset delivery (cookie): {msg}")))
            }
        }
    }

    /// Downloads the file from Roblox's CDN. No credentials are attached.
    pub fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        if !urlguard::is_allowed_download(url) {
            return Err(format!("refused to download from an unexpected host: {url}"));
        }
        let resp = match self.cdn_agent.get(url).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _)) => return Err(format!("download failed: HTTP {code}")),
            Err(e) => return Err(format!("download failed: {e}")),
        };
        let content_type = resp.content_type().to_string();
        let mut buf = Vec::new();
        resp.into_reader()
            .take(MAX_BODY)
            .read_to_end(&mut buf)
            .map_err(|e| format!("download failed: {e}"))?;
        let buf = unpack_file(buf)?;
        if !buf.starts_with(b"<roblox") {
            return Err(format!(
                "downloaded file is not a Roblox model/animation file ({content_type}, {} bytes, starts {})",
                buf.len(),
                preview_bytes(&buf)
            ));
        }
        Ok(buf)
    }

    // ---- uploading ---------------------------------------------------------

    /// Uploads an animation file through the Assets API and returns the new id.
    pub fn upload_animation(&self, name: &str, file: &[u8], creator: Creator, via: Via) -> Result<u64, String> {
        match self.upload_once(name, file, creator, via) {
            Err(e) if looks_moderated(&e) && name != "Animation" => {
                self.upload_once("Animation", file, creator, via)
            }
            other => other,
        }
    }

    fn upload_once(&self, name: &str, file: &[u8], creator: Creator, via: Via) -> Result<u64, String> {
        let (base, auth) = match via {
            Via::ApiKey => (format!("{}/assets/v1", self.ep.apis), Auth::ApiKey),
            Via::Cookie => (format!("{}/assets/user-auth/v1", self.ep.apis), Auth::Cookie),
        };
        let creator_json = match creator {
            Creator::User(id) => json!({ "userId": id.to_string() }),
            Creator::Group(id) => json!({ "groupId": id.to_string() }),
        };
        let request = json!({
            "assetType": "Animation",
            "displayName": clean_name(name),
            "description": "Uploaded with Animation Spoofer",
            "creationContext": { "creator": creator_json },
        })
        .to_string();
        let filename = if file.starts_with(b"<roblox!") { "animation.rbxm" } else { "animation.rbxmx" };
        let (boundary, body) = multipart(&request, filename, file);
        let resp = self.send(
            "POST",
            &format!("{base}/assets"),
            auth,
            &[("Content-Type", format!("multipart/form-data; boundary={boundary}"))],
            Some(&body),
        )?;
        if !resp.ok() {
            return Err(self.error_text("upload failed", &resp));
        }
        let mut op = resp.json().unwrap_or(Value::Null);
        for attempt in 0..60 {
            if let Some(id) = op_asset_id(&op) {
                return Ok(id);
            }
            if let Some(err) = op.get("error") {
                let msg = err.get("message").and_then(Value::as_str).unwrap_or("unknown error");
                return Err(self.redact(&format!("upload failed: {msg}")));
            }
            if op.get("done").and_then(Value::as_bool) == Some(true) {
                return Err("upload finished but Roblox returned no asset id".into());
            }
            let op_id = op
                .get("operationId")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    op.get("path")
                        .and_then(Value::as_str)
                        .and_then(|p| p.rsplit('/').next())
                        .map(str::to_string)
                })
                .ok_or_else(|| self.error_text("upload gave no operation id", &resp))?;
            if !op_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Err("upload gave an unexpected operation id".into());
            }
            (self.sleep)(if attempt < 5 { 1.0 } else { 2.0 });
            let poll = self.send("GET", &format!("{base}/operations/{op_id}"), auth, &[], None)?;
            if !poll.ok() {
                return Err(self.error_text("checking the upload failed", &poll));
            }
            op = poll.json().unwrap_or(Value::Null);
        }
        Err("upload timed out waiting for Roblox".into())
    }

    /// "<what>: <Roblox's message> (HTTP n)", with secrets removed.
    pub fn error_text(&self, what: &str, resp: &Resp) -> String {
        let msg = resp
            .json()
            .and_then(|v| roblox_message(&v))
            .unwrap_or_else(|| {
                let text = String::from_utf8_lossy(&resp.body).trim().to_string();
                text.chars().take(300).collect()
            });
        let msg = if msg.is_empty() { "no message".to_string() } else { msg };
        self.redact(&format!("{what}: {msg} (HTTP {})", resp.status))
    }
}

fn roblox_message(v: &Value) -> Option<String> {
    let pick = |v: &Value| {
        v.get("message")
            .or_else(|| v.get("Message"))
            .or_else(|| v.get("errorMessage"))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    pick(v)
        .or_else(|| v.get("error").and_then(|e| pick(e).or_else(|| e.as_str().map(str::to_string))))
        .or_else(|| v.get("errors").and_then(|e| e.get(0)).and_then(pick))
}

fn op_asset_id(op: &Value) -> Option<u64> {
    as_u64(op.get("response").and_then(|r| r.get("assetId")))
}

fn as_u64(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn looks_moderated(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("inappropriate") || e.contains("moderat") || e.contains("filtered")
}

/// Asset names: 50 chars max, no control characters.
pub fn clean_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(50).collect();
    let n = n.trim();
    if n.is_empty() { "Animation".into() } else { n.to_string() }
}

fn rate_limit_wait(resp: &Resp) -> f64 {
    let parse = |h: &str| resp.header(h).and_then(|v| v.trim().parse::<f64>().ok());
    let secs = parse("retry-after").or_else(|| parse("x-ratelimit-reset")).unwrap_or(30.0);
    // Some Roblox APIs send an epoch time here; never wait more than 2 minutes.
    if secs > 120.0 { 60.0 } else { secs.max(0.0) }
}

fn multipart(request_json: &str, filename: &str, file: &[u8]) -> (String, Vec<u8>) {
    let mut r = [0u8; 12];
    getrandom::getrandom(&mut r).expect("random");
    let boundary: String = format!("AnimSpoofer{}", r.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let mut body = Vec::with_capacity(file.len() + request_json.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"request\"\r\nContent-Type: application/json\r\n\r\n{request_json}\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"fileContent\"; filename=\"{filename}\"\r\nContent-Type: model/x-rbxm\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (boundary, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_removes_secrets() {
        let c = Client::new(Endpoints::roblox(), Some("KEY-1234567890".into()), Some("_|WARNING:-DO-NOT-SHARE-THIS.--abc".into()));
        let out = c.redact("bad key KEY-1234567890 and cookie _|WARNING:-DO-NOT-SHARE-THIS.--abc");
        assert!(!out.contains("KEY-1234567890"));
        assert!(!out.contains("--abc"));
    }

    #[test]
    fn credentials_refused_for_other_hosts() {
        let mut ep = Endpoints::roblox();
        ep.apis = "https://evil.example".into();
        let c = Client::new(ep, Some("secret-key-123".into()), None);
        let err = c.introspect_key().unwrap_err();
        assert!(err.contains("refused"), "{err}");
        let err = c.locate(1, None, Via::ApiKey).unwrap_err();
        assert!(err.contains("refused"), "{err}");
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  "), "Animation");
        assert_eq!(clean_name("Run\nCycle"), "RunCycle");
        assert_eq!(clean_name(&"x".repeat(80)).len(), 50);
    }

    #[test]
    fn messages_are_found() {
        assert_eq!(roblox_message(&json!({"errors":[{"message":"nope"}]})).as_deref(), Some("nope"));
        assert_eq!(roblox_message(&json!({"error":{"message":"bad"}})).as_deref(), Some("bad"));
        assert_eq!(roblox_message(&json!({"message":"m"})).as_deref(), Some("m"));
    }
}

/// Roblox's CDN can send a file gzip-compressed even when the request did not ask for it. Unpacks it (bounded, so a
/// hostile file can't fill memory); anything else is returned as it came.
pub(crate) fn unpack_file(buf: Vec<u8>) -> Result<Vec<u8>, String> {
    if !buf.starts_with(&[0x1f, 0x8b]) {
        return Ok(buf);
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&buf[..])
        .take(MAX_BODY)
        .read_to_end(&mut out)
        .map_err(|e| format!("download failed: could not unpack the gzip file: {e}"))?;
    Ok(out)
}

/// The first bytes of a file, printable ones as text and the rest as hex, for an error message.
fn preview_bytes(buf: &[u8]) -> String {
    let head = &buf[..buf.len().min(16)];
    if head.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
        format!("\"{}\"", String::from_utf8_lossy(head))
    } else {
        head.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
    }
}
