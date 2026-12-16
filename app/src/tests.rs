//! End-to-end tests against a mock Roblox server on 127.0.0.1.
//! Nothing here talks to the real Roblox.

use crate::config::Config;
use crate::roblox::Endpoints;
use crate::secrets::{MemoryStore, SecretStore, API_KEY, COOKIE};
use crate::server::{self, App};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const KEY: &str = "TEST-API-KEY-abcdef123456";
const COOKIE_VAL: &str = "_|WARNING:-DO-NOT-SHARE-THIS.--test-cookie-value";

#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

struct Mock {
    base: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

fn no_sleep(_: f64) {}
fn quiet(_: &str) {}

/// A fake Roblox. Asset ids:
/// 111 animation, downloadable with the API key.
/// 222 an image (must be skipped).
/// 333 animation nobody may download (must fail with Roblox's message).
/// 444 animation only the cookie can download, and only with place 99.
/// 555 animation already owned by user 5000 (the key's owner; must be skipped).
fn start_mock() -> Mock {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr().to_ip().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (b, s) = (base.clone(), seen.clone());
    let ops = Arc::new(AtomicU32::new(0));
    let upload_calls = Arc::new(AtomicU32::new(0));
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let mut raw_body = Vec::new();
            let _ = req.as_reader().read_to_end(&mut raw_body);
            let body = String::from_utf8_lossy(&raw_body).to_string();
            let rec = Seen {
                method: req.method().to_string(),
                path: req.url().to_string(),
                headers: req.headers().iter().map(|h| (h.field.as_str().to_string(), h.value.as_str().to_string())).collect(),
                body,
            };
            s.lock().unwrap().push(rec.clone());
            let key_ok = rec.header("x-api-key") == Some(KEY);
            let cookie_ok = rec.header("Cookie") == Some(&format!(".ROBLOSECURITY={COOKIE_VAL}"));
            let path = rec.path.split('?').next().unwrap().to_string();
            let mut extra: Option<(&str, String)> = None;
            let (status, out): (u16, Value) = match (rec.method.as_str(), path.as_str()) {
                ("GET", "/v2/assets/111/details") => (200, json!({"Name":"Punch","AssetTypeId":24,"Creator":{"CreatorType":"User","CreatorTargetId":5}})),
                ("GET", "/v2/assets/555/details") => (200, json!({"Name":"Mine","AssetTypeId":24,"Creator":{"CreatorType":"User","CreatorTargetId":5000}})),
                ("GET", "/v2/assets/222/details") => (200, json!({"Name":"Logo","AssetTypeId":1})),
                ("GET", p) if p.starts_with("/v2/assets/") => (200, json!({"Name":"Some Anim","AssetTypeId":24,"Creator":{"CreatorType":"User","CreatorTargetId":5}})),
                ("GET", "/v2/users/5/games") => (200, json!({"data":[{"rootPlace":{"id":77}}]})),
                ("POST", "/api-keys/v1/introspect") => {
                    if rec.body.contains(KEY) {
                        (200, json!({"name":"test key","authorizedUserId":5000,"scopes":[{"name":"asset","operations":["read","write"]},{"name":"legacy-asset","operations":["manage"]}]}))
                    } else {
                        (401, json!({"message":"Invalid API key"}))
                    }
                }
                ("GET", "/v1/users/authenticated") if cookie_ok => (200, json!({"id":6000,"name":"cookieuser"})),
                ("GET", "/v1/users/authenticated") => (401, json!({"errors":[{"message":"Unauthorized"}]})),
                ("GET", p) if p.starts_with("/asset-delivery-api/v1/assetId/") => {
                    if !key_ok {
                        (401, json!({"message":"Authorization has been denied for this request."}))
                    } else if p.ends_with("/111") {
                        (200, json!({"location": format!("{b}/cdn/111")}))
                    } else {
                        (403, json!({"errors":[{"message":"Asset is not authorized for this place"}]}))
                    }
                }
                ("POST", "/v2/assets/batch") => {
                    if !cookie_ok {
                        (401, json!({"errors":[{"message":"Authentication required"}]}))
                    } else if rec.header("x-csrf-token") != Some("tok1") {
                        extra = Some(("x-csrf-token", "tok1".into()));
                        (403, json!({"errors":[{"message":"Token Validation Failed"}]}))
                    } else if rec.body.contains("\"assetId\":44") && rec.header("Roblox-Place-Id") == Some("99") {
                        (200, json!([{"locations":[{"location": format!("{b}/cdn/444")}],"assetTypeId":24}]))
                    } else {
                        (200, json!([{"errors":[{"Code":403,"Message":"User is not authorized to access Asset."}]}]))
                    }
                }
                ("GET", p) if p.starts_with("/cdn/") => {
                    let mut r = tiny_http::Response::from_data(b"<roblox!\x89\xff\r\n\x1a\nFAKE".to_vec());
                    r = r.with_status_code(200);
                    let _ = req.respond(r);
                    continue;
                }
                ("POST", "/assets/v1/assets") | ("POST", "/assets/user-auth/v1/assets") => {
                    let via_key = path.starts_with("/assets/v1");
                    let n = upload_calls.fetch_add(1, Ordering::SeqCst);
                    if via_key && !key_ok {
                        (401, json!({"message":"Invalid API Key"}))
                    } else if !via_key && (!cookie_ok || rec.header("x-csrf-token") != Some("tok1")) {
                        extra = Some(("x-csrf-token", "tok1".into()));
                        (403, json!({"message":"XSRF Token Validation Failed"}))
                    } else if n == 0 {
                        extra = Some(("Retry-After", "0".into()));
                        (429, json!({"message":"Too many requests"}))
                    } else if !rec.body.contains("\"assetType\":\"Animation\"") || !rec.body.contains("name=\"fileContent\"") {
                        (400, json!({"message":"bad multipart"}))
                    } else {
                        let id = ops.fetch_add(1, Ordering::SeqCst) + 1;
                        (200, json!({"path": format!("operations/op{id}"), "operationId": format!("op{id}"), "done": false}))
                    }
                }
                ("GET", p) if p.contains("/operations/op") => {
                    let id: u64 = p.rsplit("op").next().unwrap().parse().unwrap();
                    (200, json!({"done": true, "response": {"assetId": (900000 + id).to_string()}}))
                }
                _ => (404, json!({"message":"mock: no route"})),
            };
            let mut r = tiny_http::Response::from_data(out.to_string().into_bytes()).with_status_code(status);
            if let Some((k, v)) = extra {
                r = r.with_header(tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap());
            }
            let _ = req.respond(r);
        }
    });
    Mock { base, seen }
}

/// Starts the real app server on a free port, pointed at the mock.
fn start_app(mock: &Mock, key: Option<&str>, cookie: Option<&str>) -> (Arc<App>, String) {
    let store = MemoryStore::default();
    if let Some(k) = key {
        store.set(API_KEY, k).unwrap();
    }
    if let Some(c) = cookie {
        store.set(COOKIE, c).unwrap();
    }
    let cfg = Config { uploads_per_minute: 600, ..Default::default() };
    let mut app = App::new(cfg, None, Box::new(store), Endpoints::all(&mock.base), quiet);
    app.sleep = Some(no_sleep);
    let app = Arc::new(app);
    let srv = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = srv.server_addr().to_ip().unwrap().port();
    *app.port.lock().unwrap() = port;
    let a = app.clone();
    std::thread::spawn(move || server::serve(a, srv));
    (app, format!("http://127.0.0.1:{port}"))
}

/// Minimal raw HTTP client so tests control every header (including Host).
fn raw(base: &str, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&str>) -> (u16, String, String) {
    let addr = base.trim_start_matches("http://");
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut msg = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Host")) {
        msg.push_str(&format!("Host: {addr}\r\n"));
    }
    for (k, v) in headers {
        msg.push_str(&format!("{k}: {v}\r\n"));
    }
    let body = body.unwrap_or("");
    msg.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    s.write_all(msg.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, head.to_string(), body.to_string())
}

const PLUGIN: (&str, &str) = ("X-AnimationSpoofer", "plugin");

fn wait_done(base: &str, job: &str) -> Value {
    let start = Instant::now();
    loop {
        let (st, _, body) = raw(base, "GET", &format!("/plugin/jobs/{job}"), &[PLUGIN], None);
        assert_eq!(st, 200, "{body}");
        let v: Value = serde_json::from_str(&body).unwrap();
        if v["state"] == "done" {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "job never finished: {v}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn result_for<'a>(job: &'a Value, id: &str) -> &'a Value {
    job["results"].as_array().unwrap().iter().find(|r| r["oldId"] == id).unwrap()
}

// ---- request handling / security --------------------------------------------

#[test]
fn plugin_routes_need_header_and_no_origin() {
    let mock = start_mock();
    let (_app, base) = start_app(&mock, Some(KEY), None);

    let (st, _, _) = raw(&base, "GET", "/plugin/status", &[], None);
    assert_eq!(st, 403, "missing plugin header must be refused");

    let (st, _, _) = raw(&base, "GET", "/plugin/status", &[PLUGIN, ("Origin", "https://evil.example")], None);
    assert_eq!(st, 403, "any Origin must be refused on plugin routes");

    let (st, _, _) = raw(&base, "POST", "/plugin/jobs", &[PLUGIN, ("Origin", "null"), ("Content-Type", "application/json")], Some(r#"{"ids":["111"]}"#));
    assert_eq!(st, 403);

    let (st, head, body) = raw(&base, "GET", "/plugin/status", &[PLUGIN], None);
    assert_eq!(st, 200);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["ready"], true);
    assert_eq!(v["auth"], "api-key");
    assert!(!body.contains(KEY), "status must never contain the key");
    assert!(!head.to_ascii_lowercase().contains("access-control-allow"), "no CORS headers ever");
}

#[test]
fn bad_host_and_preflight_are_refused() {
    let mock = start_mock();
    let (_app, base) = start_app(&mock, Some(KEY), None);
    let (st, _, _) = raw(&base, "GET", "/plugin/status", &[PLUGIN, ("Host", "evil.example")], None);
    assert_eq!(st, 403, "DNS-rebinding style Host must be refused");
    let (st, head, _) = raw(&base, "OPTIONS", "/plugin/jobs", &[("Origin", "https://evil.example"), ("Access-Control-Request-Method", "POST")], None);
    assert_eq!(st, 403);
    assert!(!head.to_ascii_lowercase().contains("access-control-allow"));
}

#[test]
fn settings_page_needs_token_and_own_origin() {
    let mock = start_mock();
    let (app, base) = start_app(&mock, None, None);
    let token = app.token.clone();

    let (st, _, _) = raw(&base, "GET", "/", &[], None);
    assert_eq!(st, 403);
    let (st, head, body) = raw(&base, "GET", &format!("/?t={token}"), &[], None);
    assert_eq!(st, 200);
    assert!(body.contains("Animation Spoofer"));
    assert!(head.contains("Content-Security-Policy"));

    let (st, _, _) = raw(&base, "GET", "/ui/api/state", &[], None);
    assert_eq!(st, 403);
    let (st, _, _) = raw(&base, "GET", "/ui/api/state", &[("X-Session-Token", "wrong")], None);
    assert_eq!(st, 403);
    let (st, _, _) = raw(&base, "GET", "/ui/api/state", &[("X-Session-Token", &token), ("Origin", "https://evil.example")], None);
    assert_eq!(st, 403);
    let own = base.clone();
    let (st, _, _) = raw(&base, "GET", "/ui/api/state", &[("X-Session-Token", &token), ("Origin", &own)], None);
    assert_eq!(st, 200);
}

#[test]
fn saving_key_stores_it_and_never_echoes_it() {
    let mock = start_mock();
    let (app, base) = start_app(&mock, None, None);
    let t = app.token.clone();
    let hdr = [("X-Session-Token", t.as_str()), ("Content-Type", "application/json")];

    let (st, _, _) = raw(&base, "POST", "/ui/api/key", &hdr, Some(r#"{"key":"has space"}"#));
    assert_eq!(st, 400);

    let (st, _, body) = raw(&base, "POST", "/ui/api/key", &hdr, Some(&json!({"key": KEY}).to_string()));
    assert_eq!(st, 200, "{body}");
    assert!(!body.contains(KEY));
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["hasKey"], true);
    assert_eq!(v["keyInfo"]["userId"], 5000);
    assert_eq!(app.secrets.get(API_KEY).as_deref(), Some(KEY));

    let (st, _, body) = raw(&base, "POST", "/ui/api/key/delete", &hdr, Some("{}"));
    assert_eq!(st, 200);
    assert!(body.contains("\"hasKey\":false"));
    assert_eq!(app.secrets.get(API_KEY), None);
}

#[test]
fn job_input_checked() {
    let mock = start_mock();
    let (_app, base) = start_app(&mock, Some(KEY), None);
    let hdr = [PLUGIN, ("Content-Type", "application/json")];
    let (st, _, _) = raw(&base, "POST", "/plugin/jobs", &hdr, Some(r#"{"ids":["abc"]}"#));
    assert_eq!(st, 400);
    let (st, _, _) = raw(&base, "POST", "/plugin/jobs", &hdr, Some("not json"));
    assert_eq!(st, 400);
    let (st, _, _) = raw(&base, "GET", "/plugin/jobs/nope", &[PLUGIN], None);
    assert_eq!(st, 404);
}

#[test]
fn no_credentials_means_no_job() {
    let mock = start_mock();
    let (_app, base) = start_app(&mock, None, None);
    let (st, _, body) = raw(&base, "POST", "/plugin/jobs", &[PLUGIN, ("Content-Type", "application/json")], Some(r#"{"ids":["111"]}"#));
    assert_eq!(st, 412, "{body}");
}

// ---- full spoof flows ----------------------------------------------------------

#[test]
fn spoof_with_api_key() {
    let mock = start_mock();
    let (_app, base) = start_app(&mock, Some(KEY), None);
    let req = json!({"ids":["111","222","333","555"],"target":{"kind":"user"},"placeIds":["99"]}).to_string();
    let (st, _, body) = raw(&base, "POST", "/plugin/jobs", &[PLUGIN, ("Content-Type", "application/json")], Some(&req));
    assert_eq!(st, 200, "{body}");
    let job_id = serde_json::from_str::<Value>(&body).unwrap()["jobId"].as_str().unwrap().to_string();
    let job = wait_done(&base, &job_id);

    assert_eq!(job["total"], 4);
    assert_eq!(result_for(&job, "555")["status"], "skipped", "already the key owner's");
    let r111 = result_for(&job, "111");
    assert_eq!(r111["status"], "done", "{job}");
    assert!(r111["newId"].as_str().unwrap().starts_with("9000"));
    assert_eq!(job["map"]["111"], r111["newId"]);
    assert_eq!(result_for(&job, "222")["status"], "skipped");
    let r333 = result_for(&job, "333");
    assert_eq!(r333["status"], "failed");
    assert!(r333["message"].as_str().unwrap().contains("not authorized"), "{r333}");
    assert!(!job.to_string().contains(KEY));

    let seen = mock.seen.lock().unwrap();
    // Uploaded under the key owner's user id, as an Animation.
    let upload = seen.iter().find(|s| s.path == "/assets/v1/assets" && s.body.contains("fileContent")).unwrap();
    assert!(upload.body.contains("\"userId\":\"5000\""), "{}", upload.body);
    assert!(upload.body.contains("Punch"));
    // The given place id, then the creator's own place, were tried for 333.
    let tried: Vec<_> = seen
        .iter()
        .filter(|s| s.path.ends_with("/assetId/333"))
        .map(|s| s.header("Roblox-Place-Id").unwrap_or("none").to_string())
        .collect();
    assert_eq!(tried, vec!["99", "77", "none"]);
    // The CDN never sees credentials.
    for s in seen.iter().filter(|s| s.path.starts_with("/cdn/")) {
        assert!(s.header("x-api-key").is_none() && s.header("Cookie").is_none());
    }
    // Public lookups never carry credentials either.
    for s in seen.iter().filter(|s| s.path.starts_with("/v2/assets/") || s.path.starts_with("/v2/users/")) {
        assert!(s.header("x-api-key").is_none() && s.header("Cookie").is_none(), "{}", s.path);
    }
}

#[test]
fn spoof_with_cookie_fallback_and_group_target() {
    let mock = start_mock();
    let (_app, base) = start_app(&mock, Some(KEY), Some(COOKIE_VAL));
    let req = json!({"ids":["444"],"target":{"kind":"group","groupId":"321"},"placeIds":["99"]}).to_string();
    let (st, _, body) = raw(&base, "POST", "/plugin/jobs", &[PLUGIN, ("Content-Type", "application/json")], Some(&req));
    assert_eq!(st, 200, "{body}");
    let job_id = serde_json::from_str::<Value>(&body).unwrap()["jobId"].as_str().unwrap().to_string();
    let job = wait_done(&base, &job_id);
    let r = result_for(&job, "444");
    assert_eq!(r["status"], "done", "{job}");
    assert!(!job.to_string().contains("test-cookie-value"));

    let seen = mock.seen.lock().unwrap();
    // The key was tried first, then the cookie with the CSRF dance.
    assert!(seen.iter().any(|s| s.path.ends_with("/assetId/444")));
    assert!(seen.iter().any(|s| s.path == "/v2/assets/batch" && s.header("x-csrf-token") == Some("tok1")));
    // Upload still goes through the API key, to the group.
    let upload = seen.iter().find(|s| s.path == "/assets/v1/assets" && s.body.contains("fileContent")).unwrap();
    assert!(upload.body.contains("\"groupId\":\"321\""), "{}", upload.body);
}

#[test]
fn spoof_with_cookie_only() {
    let mock = start_mock();
    let (_app, base) = start_app(&mock, None, Some(COOKIE_VAL));
    let req = json!({"ids":["444"],"placeIds":["99"]}).to_string();
    let (st, _, body) = raw(&base, "POST", "/plugin/jobs", &[PLUGIN, ("Content-Type", "application/json")], Some(&req));
    assert_eq!(st, 200, "{body}");
    let job_id = serde_json::from_str::<Value>(&body).unwrap()["jobId"].as_str().unwrap().to_string();
    let job = wait_done(&base, &job_id);
    assert_eq!(result_for(&job, "444")["status"], "done", "{job}");
    let seen = mock.seen.lock().unwrap();
    let upload = seen.iter().find(|s| s.path == "/assets/user-auth/v1/assets" && s.body.contains("fileContent") && s.header("x-csrf-token") == Some("tok1")).unwrap();
    assert!(upload.body.contains("\"userId\":\"6000\""), "{}", upload.body);
    assert!(seen.iter().all(|s| s.header("x-api-key").is_none()));
}

#[test]
fn cookie_uploads_in_parallel_share_the_csrf_token() {
    // Several workers start with no token at once; every one gets a 403 carrying the same new token. Each must retry
    // with it, not only the first one to store it.
    for _ in 0..5 {
        let mock = start_mock();
        let (_app, base) = start_app(&mock, None, Some(COOKIE_VAL));
        let req = json!({"ids":["444","445","446","447"],"placeIds":["99"]}).to_string();
        let (st, _, body) = raw(&base, "POST", "/plugin/jobs", &[PLUGIN, ("Content-Type", "application/json")], Some(&req));
        assert_eq!(st, 200, "{body}");
        let job_id = serde_json::from_str::<Value>(&body).unwrap()["jobId"].as_str().unwrap().to_string();
        let job = wait_done(&base, &job_id);
        for id in ["444", "445", "446", "447"] {
            assert_eq!(result_for(&job, id)["status"], "done", "{job}");
        }
    }
}

#[test]
fn gzip_downloads_are_unpacked() {
    let file = b"<roblox!\x89\xff\r\n\x1a\nFAKE".to_vec();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&file).unwrap();
    let packed = gz.finish().unwrap();
    assert!(packed.starts_with(&[0x1f, 0x8b]));
    assert_eq!(crate::roblox::unpack_file(packed).unwrap(), file);
    // A plain file passes through untouched.
    assert_eq!(crate::roblox::unpack_file(file.clone()).unwrap(), file);
    // A broken gzip file is an error, not garbage passed on.
    assert!(crate::roblox::unpack_file(vec![0x1f, 0x8b, 0, 1, 2]).is_err());
}
