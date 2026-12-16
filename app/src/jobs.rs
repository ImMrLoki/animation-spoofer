//! A spoof job: for each old id, find the file, download it, upload it again
//! under the chosen creator, and record old -> new (or why it failed).

use crate::roblox::{Client, Creator, Via, ANIMATION_TYPE_ID};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_IDS: usize = 5000;
const MAX_PLACES_TRIED: usize = 12;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub target: Target,
    #[serde(default)]
    pub place_ids: Vec<String>,
    /// Optional display-name hints from the plugin (Animation instance names).
    #[serde(default)]
    pub names: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    /// "user" or "group"
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub group_id: Option<String>,
}

/// Parsed, checked job input.
#[derive(Clone, Debug)]
pub struct JobPlan {
    pub ids: Vec<u64>,
    pub group: Option<u64>,
    pub places: Vec<u64>,
    pub names: HashMap<u64, String>,
}

pub fn parse_id(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() || s.len() > 19 || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse::<u64>().ok().filter(|&n| n > 0)
}

impl JobRequest {
    pub fn plan(&self) -> Result<JobPlan, String> {
        if self.ids.is_empty() {
            return Err("no ids were sent".into());
        }
        if self.ids.len() > MAX_IDS {
            return Err(format!("too many ids (max {MAX_IDS})"));
        }
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        for raw in &self.ids {
            let id = parse_id(raw).ok_or_else(|| format!("not an asset id: {raw:?}"))?;
            if seen.insert(id) {
                ids.push(id);
            }
        }
        let group = match self.target.kind.as_str() {
            "" | "user" => None,
            "group" => Some(
                self.target
                    .group_id
                    .as_deref()
                    .and_then(parse_id)
                    .ok_or("group target needs a group id")?,
            ),
            other => return Err(format!("unknown target {other:?}")),
        };
        let mut places = Vec::new();
        for p in &self.place_ids {
            if p.trim().is_empty() {
                continue;
            }
            let id = parse_id(p).ok_or_else(|| format!("not a place id: {p:?}"))?;
            if !places.contains(&id) {
                places.push(id);
            }
        }
        if places.len() > MAX_PLACES_TRIED {
            return Err(format!("too many place ids (max {MAX_PLACES_TRIED})"));
        }
        let names = self
            .names
            .iter()
            .filter_map(|(k, v)| parse_id(k).map(|id| (id, v.chars().take(100).collect())))
            .collect();
        Ok(JobPlan { ids, group, places, names })
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum ItemStatus {
    Done,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemResult {
    pub old_id: String,
    pub status: ItemStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobState {
    pub id: String,
    pub state: String, // "running" | "done" | "error"
    pub total: usize,
    pub finished: usize,
    pub error: Option<String>,
    pub results: Vec<ItemResult>,
    /// old id -> new id for every success
    pub map: HashMap<String, String>,
}

pub type SharedJob = Arc<Mutex<JobState>>;

/// Fixed-window limiter for uploads (as upstream does).
pub struct Limiter {
    per_minute: u32,
    window: Mutex<(Instant, u32)>,
}

impl Limiter {
    pub fn new(per_minute: u32) -> Self {
        Self { per_minute: per_minute.max(1), window: Mutex::new((Instant::now(), 0)) }
    }
    pub fn wait(&self) {
        loop {
            let mut w = self.window.lock().unwrap();
            let elapsed = w.0.elapsed();
            if elapsed >= Duration::from_secs(60) {
                *w = (Instant::now(), 0);
            }
            if w.1 < self.per_minute {
                w.1 += 1;
                return;
            }
            let left = Duration::from_secs(60).saturating_sub(elapsed);
            drop(w);
            std::thread::sleep(left.min(Duration::from_secs(1)));
        }
    }
}

pub struct Runner {
    pub client: Arc<Client>,
    pub creator: Creator,
    pub plan: JobPlan,
    pub limiter: Arc<Limiter>,
    pub workers: usize,
    pub log: fn(&str),
}

struct Ctx {
    client: Arc<Client>,
    creator: Creator,
    places: Vec<u64>,
    names: HashMap<u64, String>,
    limiter: Arc<Limiter>,
    creator_places: Mutex<HashMap<String, Vec<u64>>>,
}

impl Runner {
    /// Runs the whole job on worker threads and fills `job` as items finish.
    pub fn run(self, job: SharedJob) {
        let queue = Arc::new(Mutex::new(self.plan.ids.iter().copied().collect::<VecDeque<_>>()));
        let ctx = Arc::new(Ctx {
            client: self.client,
            creator: self.creator,
            places: self.plan.places.clone(),
            names: self.plan.names.clone(),
            limiter: self.limiter,
            creator_places: Mutex::new(HashMap::new()),
        });
        let log = self.log;
        let mut handles = Vec::new();
        for _ in 0..self.workers.max(1).min(self.plan.ids.len().max(1)) {
            let queue = queue.clone();
            let ctx = ctx.clone();
            let job = job.clone();
            handles.push(std::thread::spawn(move || loop {
                let Some(id) = queue.lock().unwrap().pop_front() else { break };
                let result = spoof_one(&ctx, id);
                let line = match &result.status {
                    ItemStatus::Done => format!("{} -> {}", result.old_id, result.new_id.clone().unwrap_or_default()),
                    ItemStatus::Skipped => format!("{} skipped: {}", result.old_id, result.message.clone().unwrap_or_default()),
                    ItemStatus::Failed => format!("{} failed: {}", result.old_id, result.message.clone().unwrap_or_default()),
                };
                let mut j = job.lock().unwrap();
                if let (ItemStatus::Done, Some(new)) = (&result.status, &result.new_id) {
                    j.map.insert(result.old_id.clone(), new.clone());
                }
                j.results.push(result);
                j.finished += 1;
                log(&format!("[{}/{}] {line}", j.finished, j.total));
            }));
        }
        for h in handles {
            let _ = h.join();
        }
        let mut j = job.lock().unwrap();
        j.state = "done".into();
    }
}

fn result(id: u64, status: ItemStatus, new_id: Option<u64>, message: Option<String>) -> ItemResult {
    ItemResult { old_id: id.to_string(), status, new_id: new_id.map(|n| n.to_string()), message }
}

fn spoof_one(ctx: &Ctx, id: u64) -> ItemResult {
    let client = &ctx.client;
    let details = client.asset_details(id).unwrap_or_default();
    if let Some(t) = details.type_id {
        if t != ANIMATION_TYPE_ID {
            return result(id, ItemStatus::Skipped, None, Some(format!("not an animation (asset type {t})")));
        }
    }

    if details.creator == Some(ctx.creator) {
        return result(id, ItemStatus::Skipped, None, Some("already owned by the upload target".into()));
    }

    // Places to try: the ones the user gave, then the creator's own games.
    let mut places: Vec<Option<u64>> = ctx.places.iter().map(|p| Some(*p)).collect();
    if let Some(creator) = details.creator {
        let key = format!("{creator:?}");
        let extra = {
            let mut cache = ctx.creator_places.lock().unwrap();
            cache.entry(key).or_insert_with(|| client.creator_places(creator)).clone()
        };
        for p in extra {
            if places.len() >= MAX_PLACES_TRIED {
                break;
            }
            if !places.contains(&Some(p)) {
                places.push(Some(p));
            }
        }
    }
    places.push(None);

    let mut vias = Vec::new();
    if client.has_key() {
        vias.push(Via::ApiKey);
    }
    if client.has_cookie() {
        vias.push(Via::Cookie);
    }

    let mut last_err = String::from("no way to download (save an API key or cookie in the app)");
    let mut located = None;
    'outer: for via in &vias {
        for place in &places {
            match client.locate(id, *place, *via) {
                Ok(l) => {
                    located = Some(l);
                    break 'outer;
                }
                Err(e) => last_err = e,
            }
        }
    }
    let Some(located) = located else {
        return result(id, ItemStatus::Failed, None, Some(last_err));
    };
    if let Some(t) = located.type_id {
        if t != ANIMATION_TYPE_ID {
            return result(id, ItemStatus::Skipped, None, Some(format!("not an animation (asset type {t})")));
        }
    }

    let file = match client.download(&located.url) {
        Ok(f) => f,
        Err(e) => return result(id, ItemStatus::Failed, None, Some(e)),
    };

    let name = details
        .name
        .or_else(|| ctx.names.get(&id).cloned())
        .unwrap_or_else(|| format!("Animation {id}"));
    let via = if client.has_key() { Via::ApiKey } else { Via::Cookie };
    ctx.limiter.wait();
    match client.upload_animation(&name, &file, ctx.creator, via) {
        Ok(new_id) => result(id, ItemStatus::Done, Some(new_id), None),
        Err(e) => result(id, ItemStatus::Failed, None, Some(e)),
    }
}

pub fn new_job_id() -> String {
    let mut r = [0u8; 8];
    getrandom::getrandom(&mut r).expect("random");
    r.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(json: &str) -> JobRequest {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn plan_dedupes_and_checks() {
        let p = req(r#"{"ids":["123","123"," 456 "],"target":{"kind":"user"},"placeIds":["99",""]}"#).plan().unwrap();
        assert_eq!(p.ids, vec![123, 456]);
        assert_eq!(p.places, vec![99]);
        assert_eq!(p.group, None);
    }

    #[test]
    fn plan_rejects_bad_input() {
        assert!(req(r#"{"ids":[]}"#).plan().is_err());
        assert!(req(r#"{"ids":["12a"]}"#).plan().is_err());
        assert!(req(r#"{"ids":["-5"]}"#).plan().is_err());
        assert!(req(r#"{"ids":["0"]}"#).plan().is_err());
        assert!(req(r#"{"ids":["99999999999999999999"]}"#).plan().is_err());
        assert!(req(r#"{"ids":["1"],"target":{"kind":"group"}}"#).plan().is_err());
        assert!(req(r#"{"ids":["1"],"target":{"kind":"other"}}"#).plan().is_err());
        assert!(req(r#"{"ids":["1"],"placeIds":["x"]}"#).plan().is_err());
    }

    #[test]
    fn plan_group_target() {
        let p = req(r#"{"ids":["1"],"target":{"kind":"group","groupId":"777"}}"#).plan().unwrap();
        assert_eq!(p.group, Some(777));
    }

    #[test]
    fn limiter_allows_burst_up_to_limit() {
        let l = Limiter::new(5);
        let t = Instant::now();
        for _ in 0..5 {
            l.wait();
        }
        assert!(t.elapsed() < Duration::from_millis(200));
    }
}
