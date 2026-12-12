//! op.gg esports "probuilds" client: recent pro games for a champion in a role.
//!
//! Pages are cached in memory for `PAGE_TTL`. A feed per (region, champion, position) accumulates
//! the loaded pages for the UI; failures are logged and surface as a quiet message, never a panic.

use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, warn};

use crate::domain::probuilds::{ProGame, ProMeta, ProPage, parse_page};

pub const BASE: &str = "https://esports.op.gg/api/probuilds/games";
pub const PAGE_TTL: Duration = Duration::from_secs(30 * 60);
const TIMEOUT: Duration = Duration::from_secs(12);
const USER_AGENT: &str = "draftly";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FeedKey {
    pub region: String,
    pub champion_id: i32,
    pub position: String,
}

/// What the UI shows for one key: every loaded game so far plus where more can be fetched from.
#[derive(Debug, Clone, Default)]
pub struct Feed {
    pub rows: Vec<ProGame>,
    pub meta: ProMeta,
    pub next_cursor: Option<String>,
    pub has_more: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// The first page has arrived (possibly empty).
    pub loaded: bool,
    started: Option<Instant>,
}

type PageKey = (String, i32, String, String);

pub struct ProBuilds {
    http: Client,
    pages: Mutex<HashMap<PageKey, (Instant, Arc<ProPage>)>>,
    feeds: Mutex<HashMap<FeedKey, Arc<Feed>>>,
    repaint: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl Default for ProBuilds {
    fn default() -> Self {
        Self::new()
    }
}

impl ProBuilds {
    pub fn new() -> Self {
        let http = Client::builder()
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .expect("probuilds reqwest client");
        Self {
            http,
            pages: Mutex::new(HashMap::new()),
            feeds: Mutex::new(HashMap::new()),
            repaint: Mutex::new(None),
        }
    }

    pub fn set_repaint(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.repaint.lock().unwrap() = Some(Arc::new(f));
    }

    fn wake(&self) {
        let cb = self.repaint.lock().unwrap().clone();
        if let Some(cb) = cb {
            cb();
        }
    }

    /// The feed as loaded so far, and starts loading its first page when it has none (or its
    /// first page is older than the TTL). Cheap enough to call every frame.
    pub fn feed(self: &Arc<Self>, key: &FeedKey) -> Arc<Feed> {
        let (snap, start) = {
            let mut feeds = self.feeds.lock().unwrap();
            let stale = feeds
                .get(key)
                .is_none_or(|f| !f.loading && f.started.is_none_or(|t| t.elapsed() >= PAGE_TTL));
            if stale {
                let fresh = Arc::new(Feed { loading: true, started: Some(Instant::now()), ..Default::default() });
                feeds.insert(key.clone(), Arc::clone(&fresh));
                (fresh, true)
            } else {
                (Arc::clone(&feeds[key]), false)
            }
        };
        if start {
            self.spawn_fetch(key.clone(), None);
        }
        snap
    }

    /// Fetch the next page for `key` unless one is already loading or there is none.
    pub fn load_more(self: &Arc<Self>, key: &FeedKey) {
        let cursor = {
            let mut feeds = self.feeds.lock().unwrap();
            let Some(f) = feeds.get_mut(key) else { return };
            if f.loading || !f.has_more {
                return;
            }
            let Some(cursor) = f.next_cursor.clone() else { return };
            Arc::make_mut(f).loading = true;
            cursor
        };
        self.spawn_fetch(key.clone(), Some(cursor));
    }

    /// Try again after an error (the first page, or the page after what is loaded).
    pub fn retry(self: &Arc<Self>, key: &FeedKey) {
        let cursor = {
            let mut feeds = self.feeds.lock().unwrap();
            let Some(f) = feeds.get_mut(key) else { return };
            if f.loading || f.error.is_none() {
                return;
            }
            let f = Arc::make_mut(f);
            f.loading = true;
            f.error = None;
            if f.loaded { f.next_cursor.clone() } else { None }
        };
        self.spawn_fetch(key.clone(), cursor);
    }

    fn spawn_fetch(self: &Arc<Self>, key: FeedKey, cursor: Option<String>) {
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let result = this.page(&key, cursor.as_deref().unwrap_or("")).await;
            {
                let mut feeds = this.feeds.lock().unwrap();
                if let Some(f) = feeds.get_mut(&key) {
                    let f = Arc::make_mut(f);
                    f.loading = false;
                    match result {
                        Ok(page) => {
                            f.error = None;
                            f.loaded = true;
                            for g in &page.rows {
                                if !f.rows.iter().any(|r| r.key == g.key) {
                                    f.rows.push(g.clone());
                                }
                            }
                            f.meta.merge(page.meta.clone());
                            f.next_cursor = page.next_cursor.clone();
                            f.has_more = page.has_more;
                        }
                        Err(e) => {
                            warn!("pro builds unavailable: {e}");
                            f.error = Some(e);
                        }
                    }
                }
            }
            this.wake();
        });
    }

    async fn page(&self, key: &FeedKey, cursor: &str) -> Result<Arc<ProPage>, String> {
        let pk: PageKey = (key.region.clone(), key.champion_id, key.position.clone(), cursor.to_string());
        if let Some((at, page)) = self.pages.lock().unwrap().get(&pk)
            && at.elapsed() < PAGE_TTL
        {
            return Ok(Arc::clone(page));
        }
        let champ = key.champion_id.to_string();
        let resp = self
            .http
            .get(BASE)
            .header("accept", "application/json")
            .query(&[
                ("region", key.region.as_str()),
                ("cursor", cursor),
                ("championId", champ.as_str()),
                ("position", key.position.as_str()),
                ("hl", "en_US"),
            ])
            .send()
            .await
            .map_err(|e| format!("request failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("HTTP {status}"));
        }
        let body = resp.text().await.map_err(|e| format!("read failed: {e}"))?;
        let page = Arc::new(parse_page(&body)?);
        debug!("pro builds: {} games for {pk:?}", page.rows.len());
        let mut pages = self.pages.lock().unwrap();
        pages.retain(|_, (at, _)| at.elapsed() < PAGE_TTL);
        pages.insert(pk, (Instant::now(), Arc::clone(&page)));
        Ok(page)
    }
}
