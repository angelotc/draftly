use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use tracing::{info, warn};

use crate::domain::config::{Config, StreamConfig, data_dir, save_ui_settings};
use crate::domain::lcu::LcuCreds;
use crate::domain::live::{LiveGame, parse_live};
use crate::domain::players::PlayerStats;
use crate::domain::review::{SOURCE_LIVE, SOURCE_REPLAYED};
use crate::domain::scoring::{ChampStats, Comfort, DraftOdds, LANES, TIER_BLENDED, draft_odds};
use crate::domain::threat;
use crate::domain::state::{Event, Session, Stage};
use crate::data::lcu::{LcuClient, read_lockfile};
use crate::data::lcu_data::{Mastery, fetch_mastery, sync_history};
use crate::data::live::{GameRecorder, LiveClient};
use crate::data::opgg::OpGG;
use crate::data::pro::load_comp_builds;
use crate::data::probuilds::ProBuilds;
use crate::domain::comp_builds::CompBuilds;
use crate::data::players::{PlayerClient, game_refs, load_all, region};
use crate::data::store::Store;
use crate::data::stream::{LiveStreamer, StreamDraftPayload};

use super::recommender::{BuildEvaluation, Evaluation, Recommender};
use super::review::{build_review, decision_board};
use super::views::{
    ChampRef, ClientScreen, ExploreReportView, GameScreen, HeaderView, ProTarget, ReviewListView, bans_view, build_view,
    explore_report_view, header_view, ingame_build_view, local_offset_secs, picks_view,
    players_view, review_list_view, stage_message,
};

pub const SYNC_EVERY: Duration = Duration::from_secs(20);
pub const LIVE_POLL: Duration = Duration::from_secs(2);
pub const PLAYERS_RETRY: Duration = Duration::from_secs(30);
pub const STATS_RETRY: Duration = Duration::from_secs(30);
/// Past drafts the review view lists, and how many of the newest ones backfill looks at.
pub const REVIEW_DRAFTS: usize = 30;

#[derive(Debug, Clone)]
pub enum ScreenUpdate {
    Client(ClientScreen),
    Game(GameScreen),
}

impl ScreenUpdate {
    pub fn is_game(&self) -> bool {
        matches!(self, ScreenUpdate::Game(_))
    }
}

fn current_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let s = secs % 60;
    let m = (secs / 60) % 60;
    let h = (secs / 3600) % 24;
    format!("{h:02}:{m:02}:{s:02}")
}

/// (champion id, role, tier, enemy lane -> id, off-lane enemies given a floor weight)
type BuildKey = (i32, String, String, Vec<(String, i32)>, Vec<String>);

struct InnerState {
    cfg: Config,
    session: Session,
    user_hidden: bool,
    idle_message: String,
    notice: Option<(String, String)>,
    draft_id: Option<i64>,
    last_eval: Option<Evaluation>,
    last_odds: Option<DraftOdds>,
    stats_pending: HashSet<(i32, String)>,
    stats_retry_at: HashMap<(i32, String), Instant>,
    build_cache: Option<(BuildKey, BuildEvaluation)>,
    build_pending: HashSet<BuildKey>,
    pool_loading: HashSet<(String, String)>,
    mastery: HashMap<i32, Mastery>,
    synced_at: Option<Instant>,
    preload_msg: String,
    preloaded: HashSet<(String, String)>,
    ingame_shown: bool,
    players: Option<(i64, Vec<PlayerStats>)>,
    players_loading: bool,
    players_retry_at: Option<Instant>,
    live: Option<LiveGame>,
    last_role: String,
    recorder: GameRecorder,
    live_url: Option<String>,
}

pub struct Controller {
    pub store: Option<Arc<Store>>,
    pub rec: Mutex<Option<Arc<Recommender>>>,
    pub streamer: Arc<LiveStreamer>,
    pub probuilds: Arc<ProBuilds>,
    /// Competitive (GRID) builds, loaded the first time the Pro builds tab asks for them.
    comp_builds: Mutex<CompLoad>,
    state: Mutex<InnerState>,
    live_client: tokio::sync::Mutex<Option<LiveClient>>,
    screen_tx: watch::Sender<ScreenUpdate>,
    render_seq: AtomicU64,
    pub on_repaint: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    pub lockfile_watch: Arc<tokio::sync::RwLock<String>>,
    backfill: tokio::sync::Mutex<()>,
}

/// Where the competitive builds stand.
#[derive(Clone)]
pub enum CompLoad {
    NotLoaded,
    Loading,
    Ready(Arc<CompBuilds>),
    /// No file, or an unusable one: why, for the panel.
    Unavailable(String),
}

/// Header for `role` at `tier`: the tier's label and the window of data behind it.
fn header_for(rec: Option<&Recommender>, role: Option<&str>, tier: &str, days: u32) -> HeaderView {
    let window = rec.map_or_else(|| format!("Master+ last {days} days"), |r| r.window_label());
    header_view(role, tier, &window)
}

impl Controller {
    pub fn new(cfg: Config, store: Option<Arc<Store>>) -> (Arc<Self>, watch::Receiver<ScreenUpdate>) {
        let lockfile = Arc::new(tokio::sync::RwLock::new(cfg.lockfile.clone()));
        let init_screen = ScreenUpdate::Client(ClientScreen {
            pro: None,
            header: header_for(None, None, TIER_BLENDED, cfg.days),
            status: "waiting".into(),
            message: "Waiting for the League client...".into(),
            detail: String::new(),
            stage: Stage::Idle,
            bans: None,
            picks: None,
            build: None,
            explore: false,
            updated_hms: current_hms(),
            live_url: None,
            auto_copy_live_url: cfg.stream.auto_copy_link,
        });
        let (screen_tx, screen_rx) = watch::channel(init_screen);
        let rec_every = cfg.record_every;
        let ctl = Arc::new(Self {
            store,
            rec: Mutex::new(None),
            streamer: Arc::new(LiveStreamer::new()),
            probuilds: Arc::new(ProBuilds::new()),
            comp_builds: Mutex::new(CompLoad::NotLoaded),
            state: Mutex::new(InnerState {
                cfg,
                session: Session::default(),
                user_hidden: false,
                idle_message: "Waiting for the League client...".into(),
                notice: None,
                draft_id: None,
                last_eval: None,
                last_odds: None,
                stats_pending: HashSet::new(),
                stats_retry_at: HashMap::new(),
                build_cache: None,
                build_pending: HashSet::new(),
                pool_loading: HashSet::new(),
                mastery: HashMap::new(),
                synced_at: None,
                preload_msg: String::new(),
                preloaded: HashSet::new(),
                ingame_shown: false,
                players: None,
                players_loading: false,
                players_retry_at: None,
                live: None,
                last_role: String::new(),
                recorder: GameRecorder::new(data_dir().join("recordings"), rec_every),
                live_url: None,
            }),
            live_client: tokio::sync::Mutex::new(None),
            screen_tx,
            render_seq: AtomicU64::new(0),
            on_repaint: Mutex::new(None),
            lockfile_watch: lockfile,
            backfill: tokio::sync::Mutex::new(()),
        });
        (ctl, screen_rx)
    }

    pub fn set_repaint_hook(&self, hook: impl Fn() + Send + Sync + 'static) {
        let hook = Arc::new(hook);
        let pb_hook = Arc::clone(&hook);
        self.probuilds.set_repaint(move || pb_hook());
        *self.on_repaint.lock().unwrap() = Some(Box::new(move || hook()));
    }

    fn emit(&self, update: ScreenUpdate) {
        let _ = self.screen_tx.send(update);
        if let Some(cb) = self.on_repaint.lock().unwrap().as_ref() {
            cb();
        }
    }

    pub fn user_hidden(&self) -> bool {
        self.state.lock().unwrap().user_hidden
    }

    pub fn set_user_hidden(&self, hidden: bool) {
        self.state.lock().unwrap().user_hidden = hidden;
    }

    pub fn ingame_screen_active(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.session.stage() == Stage::Ingame && st.ingame_shown
    }

    pub fn set_idle_message(&self, msg: impl Into<String>) {
        self.state.lock().unwrap().idle_message = msg.into();
    }

    pub fn set_simulate_data(
        &self,
        players: Option<(i64, Vec<PlayerStats>)>,
        live: Option<LiveGame>,
        ingame: bool,
    ) {
        let mut st = self.state.lock().unwrap();
        if let Some(p) = players {
            st.players = Some(p);
        }
        if let Some(l) = live {
            st.live = Some(l);
        }
        if ingame {
            st.session.phase = Some("InProgress".into());
            st.ingame_shown = true;
        }
    }

    pub async fn boot(self: &Arc<Self>) -> Result<(), String> {
        self.show_status("Loading champion data...", "waiting");
        let cfg = self.state.lock().unwrap().cfg.clone();
        let rec = Recommender::load(cfg).await?;
        *self.rec.lock().unwrap() = Some(Arc::new(rec));
        self.render(self.clone()).await;
        Ok(())
    }

    pub fn get_rec(&self) -> Option<Arc<Recommender>> {
        self.rec.lock().unwrap().clone()
    }

    pub fn tier(&self) -> String {
        TIER_BLENDED.to_string()
    }

    pub fn main_role(&self) -> Option<String> {
        if let Some(store) = &self.store {
            let top = store.top_roles(1);
            if let Some(r) = top.into_iter().next() {
                return Some(r);
            }
        }
        let st = self.state.lock().unwrap();
        st.last_eval
            .as_ref()
            .map(|e| e.role.clone())
            .or_else(|| (!st.last_role.is_empty()).then(|| st.last_role.clone()))
    }

    pub async fn explore_report(&self, role: &str, tier: &str) -> Result<ExploreReportView, String> {
        let rec = self.get_rec().ok_or_else(|| "stats not ready".to_string())?;
        let (report, t, window) = rec.blind_report(role, Some(tier)).await;
        Ok(explore_report_view(&report, &rec.champs, role, &t, &window))
    }

    fn comfort_for(&self, role: &str) -> HashMap<i32, Comfort> {
        let (half_life, mastery) = {
            let st = self.state.lock().unwrap();
            let hl = st.cfg.weights_for(role).comfort.half_life;
            (hl, st.mastery.clone())
        };
        let mut out: HashMap<i32, Comfort> = mastery
            .into_iter()
            .map(|(cid, m)| {
                (
                    cid,
                    Comfort {
                        mastery: m.points,
                        ..Default::default()
                    },
                )
            })
            .collect();
        if let Some(store) = &self.store {
            for (cid, (games, wins, eff_games, eff_wins)) in store.champ_record(Some(role), half_life) {
                let m = out.get(&cid).map_or(0, |c| c.mastery);
                out.insert(
                    cid,
                    Comfort {
                        games,
                        wins,
                        mastery: m,
                        eff_games: Some(eff_games),
                        eff_wins: Some(eff_wins),
                    },
                );
            }
        }
        out
    }

    pub fn show_status(&self, message: &str, kind: &str) {
        let rec = self.get_rec();
        let st = self.state.lock().unwrap();
        let stage = st.session.stage();
        let tier = TIER_BLENDED.to_string();
        let header = header_for(rec.as_deref(), None, &tier, st.cfg.days);
        if stage == Stage::Ingame && st.ingame_shown {
            let (teams, players_note) = Self::game_players_snapshot(&st, rec.as_deref());
            self.emit(ScreenUpdate::Game(GameScreen {
                pro: None,
                header,
                status: kind.to_string(),
                build: None,
                build_note: message.to_string(),
                teams,
                players_note,
            }));
            return;
        }
        let explore = !stage.is_draft() && rec.is_some();
        self.emit(ScreenUpdate::Client(ClientScreen {
            pro: None,
            header,
            status: kind.to_string(),
            message: message.to_string(),
            detail: String::new(),
            stage,
            bans: None,
            picks: None,
            build: None,
            explore,
            updated_hms: current_hms(),
            live_url: st.live_url.clone(),
            auto_copy_live_url: st.cfg.stream.auto_copy_link,
        }));
    }

    fn game_players_snapshot(
        st: &InnerState,
        rec: Option<&Recommender>,
    ) -> (Option<Vec<super::views::TeamView>>, String) {
        let Some((_, list)) = &st.players else {
            let msg = if st.players_loading {
                "Loading players..."
            } else {
                "Player stats unavailable (League client not reachable)."
            };
            return (None, msg.to_string());
        };
        let Some(rec) = rec else {
            return (None, "No player data for this game.".to_string());
        };
        if list.is_empty() {
            return (None, "No player data for this game.".to_string());
        }
        (Some(players_view(list, &rec.champs)), String::new())
    }

    /// Non-blocking render: computes instantly from whatever pools/stats/builds are already in
    /// memory and spawns background tasks for anything missing (never holding a lock over HTTP!).
    pub async fn render(&self, self_arc: Arc<Self>) {
        let seq = self.render_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let rec = self.get_rec();

        // Snapshot everything under a tiny synchronous lock, then drop it immediately.
        let snap = {
            let st = self.state.lock().unwrap();
            if let Some((msg, kind)) = &st.notice {
                let msg = msg.clone();
                let kind = kind.clone();
                drop(st);
                self.show_status(&msg, &kind);
                return;
            }
            let stage = st.session.stage();
            let tier = TIER_BLENDED.to_string();
            let days = st.cfg.days;

            if stage == Stage::Ingame && st.ingame_shown {
                let (teams, mut players_note) = Self::game_players_snapshot(&st, rec.as_deref());
                let need_players = st.players.is_none()
                    && !st.players_loading
                    && st.players_retry_at.is_none_or(|t| Instant::now() >= t);
                let live = st.live.clone();
                let last_role = st.last_role.clone();
                let build_cache = st.build_cache.clone();
                let cfg = st.cfg.clone();
                drop(st);

                if need_players {
                    players_note = "Loading players...".to_string();
                    self_arc.clone().spawn_players();
                }

                let mut build = None;
                let mut build_note = String::new();
                let mut kind = "active".to_string();
                let mut role_out = None;
                let mut pro = None;

                if let (Some(g), Some(rec)) = (&live, &rec) {
                    let cid = rec.champs.id_from_slug(&g.champion);
                    let role = if !g.role.is_empty() {
                        g.role.clone()
                    } else {
                        last_role
                    };
                    if let (Some(cid), true) = (cid, !role.is_empty()) {
                        role_out = Some(role.clone());
                        // The lane opponent comes from the Live Client Data API (enemy by lane).
                        pro = Some(ProTarget {
                            champ: ChampRef::from_id(cid, &rec.champs),
                            role: role.clone(),
                            opponent: g
                                .enemies
                                .get(&role)
                                .and_then(|n| rec.champs.id_from_slug(n))
                                .map(|id| ChampRef::from_id(id, &rec.champs)),
                            region: cfg.probuilds_region.clone(),
                        });
                        let enemies: HashMap<String, i32> = g
                            .enemies
                            .iter()
                            .filter_map(|(lane, name)| rec.champs.id_from_slug(name).map(|id| (lane.clone(), id)))
                            .collect();
                        let mut sorted_e: Vec<(String, i32)> = enemies.iter().map(|(l, &c)| (l.clone(), c)).collect();
                        sorted_e.sort();
                        let lane_threat: HashMap<String, f64> = if cfg.threat_scaling {
                            threat::threat(&g.players, g.game_time, |id| {
                                rec.assets.items.get(&id).map_or(0, |it| it.gold)
                            })
                        } else {
                            HashMap::new()
                        };
                        let weights = cfg.build_weights_for(&role);
                        let mut extra_lanes: Vec<String> = lane_threat
                            .iter()
                            .filter(|&(lane, &m)| m >= threat::FED && !weights.contains_key(lane.as_str()))
                            .map(|(lane, _)| lane.clone())
                            .collect();
                        extra_lanes.sort();
                        let key = (cid, role.clone(), tier.clone(), sorted_e, extra_lanes.clone());
                        if let Some((ck, bev)) = &build_cache
                            && *ck == key
                        {
                            let mult: HashMap<i32, f64> = lane_threat
                                .iter()
                                .filter_map(|(lane, &m)| enemies.get(lane).map(|&id| (id, m)))
                                .collect();
                            let scaled = bev.with_threat(&mult);
                            build = Some(ingame_build_view(g, Some(&scaled), &rec.champs, &rec.assets));
                            if std::env::var_os("DRAFTLY_DUMP_BUILD").is_some()
                                && let Some(b) = &build
                            {
                                for sec in &b.sections {
                                    eprintln!("[{}] {}", sec.title, sec.state);
                                    for o in &sec.options {
                                        let names: Vec<&str> = o.parts.iter().map(|p| p.name.as_str()).collect();
                                        let vs: Vec<String> = o
                                            .vs
                                            .iter()
                                            .map(|v| format!("{} {:+.2}", v.champ.name, v.weighted))
                                            .collect();
                                        eprintln!(
                                            "  {:<28} wr {:.1} games {} matchup {:+.2} | {}",
                                            names.join("+"),
                                            o.wr,
                                            o.games,
                                            o.matchup,
                                            vs.join(", ")
                                        );
                                    }
                                }
                            }
                        } else {
                            build_note = "Loading build...".to_string();
                            kind = "waiting".to_string();
                            let extra: HashMap<String, f64> = extra_lanes
                                .into_iter()
                                .map(|l| (l, threat::FLOOR_WEIGHT))
                                .collect();
                            self_arc.clone().spawn_build(key, enemies, extra);
                        }
                    } else {
                        build_note = "No build: champion or role unknown in this game.".to_string();
                    }
                } else {
                    build_note = "Waiting for game data...".to_string();
                }

                self.emit(ScreenUpdate::Game(GameScreen {
                    pro,
                    header: header_for(rec.as_deref(), role_out.as_deref(), &tier, days),
                    status: kind,
                    build,
                    build_note,
                    teams,
                    players_note,
                }));
                return;
            }

            if !stage.is_draft() || st.session.draft.is_none() {
                let msg = if stage == Stage::Idle {
                    st.idle_message.clone()
                } else {
                    stage_message(stage).to_string()
                };
                let detail = if stage.is_pre_draft() {
                    st.preload_msg.clone()
                } else {
                    String::new()
                };
                let explore = rec.is_some();
                let auto_copy_live_url = st.cfg.stream.auto_copy_link;
                drop(st);
                self.emit(ScreenUpdate::Client(ClientScreen {
                    pro: None,
                    header: header_for(rec.as_deref(), None, &tier, days),
                    status: "waiting".into(),
                    message: msg,
                    detail,
                    stage,
                    bans: None,
                    picks: None,
                    build: None,
                    explore,
                    updated_hms: current_hms(),
                    live_url: None,
                    auto_copy_live_url,
                }));
                return;
            }

            let draft = st.session.draft.clone().unwrap();
            let frozen = st.session.frozen.clone();
            let pickable = st.session.pickable.clone();
            let enemy_lanes = st.session.enemy_lanes.clone();
            let cfg = st.cfg.clone();
            let build_cache = st.build_cache.clone();
            let live_url = st.live_url.clone();
            (stage, tier, days, draft, frozen, pickable, enemy_lanes, cfg, build_cache, live_url)
        };

        let (stage, tier, days, draft, frozen, pickable, enemy_lanes, cfg, build_cache, live_url) = snap;
        let auto_copy_live_url = cfg.stream.auto_copy_link;
        let Some(rec) = rec else {
            return;
        };
        let Some(role) = Recommender::role_for(&draft) else {
            self.emit(ScreenUpdate::Client(ClientScreen {
                pro: None,
                header: header_for(Some(&rec), None, &tier, days),
                status: "waiting".into(),
                message: "No assigned role in this queue - recommendations need a position (draft or ranked).".into(),
                detail: String::new(),
                stage,
                bans: None,
                picks: None,
                build: None,
                explore: false,
                updated_hms: current_hms(),
                live_url,
                auto_copy_live_url,
            }));
            return;
        };

        // Check if the role's pool is already cached in memory; if not, kick off async load and show progress!
        if !rec.has_pool(&role, Some(&tier)) {
            self_arc.clone().spawn_pool(role.clone(), tier.clone());
            self.emit(ScreenUpdate::Client(ClientScreen {
                pro: None,
                header: header_for(Some(&rec), Some(&role), &tier, days),
                status: "waiting".into(),
                message: format!("Loading {role} stats ({tier})..."),
                detail: String::new(),
                stage,
                bans: None,
                picks: None,
                build: None,
                explore: false,
                updated_hms: current_hms(),
                live_url,
                auto_copy_live_url,
            }));
            return;
        }

        let comfort = self.comfort_for(&role);
        let Ok(mut ev) = rec
            .evaluate(&draft, pickable.as_ref(), Some(&enemy_lanes), &comfort)
            .await
        else {
            self.show_status("Error scoring draft", "error");
            return;
        };
        if let Some(fr) = &frozen
            && let Ok(fr_ev) = rec
                .evaluate(fr, pickable.as_ref(), Some(&enemy_lanes), &comfort)
                .await
        {
            ev.recs = fr_ev.recs;
        }

        let odds = self.compute_odds(&self_arc, &rec, &ev, &cfg);
        let picks = picks_view(&ev, &rec.champs, &enemy_lanes, odds.as_ref(), cfg.picks_shown, rec.pro.as_deref());

        let bans = if stage == Stage::Ban {
            rec.bans(&draft, pickable.as_ref(), &comfort)
                .await
                .ok()
                .map(|b| bans_view(&b, &rec.champs))
        } else {
            None
        };

        // Pro games follow the champion you lock or, before that, the one you hover.
        let my_champ = if ev.draft.my_locked != 0 {
            ev.draft.my_locked
        } else {
            ev.draft.allies.iter().find(|s| s.is_me).map_or(0, |s| s.champion_id)
        };
        let pro = (my_champ != 0 && !ev.role.is_empty()).then(|| ProTarget {
            champ: ChampRef::from_id(my_champ, &rec.champs),
            role: ev.role.clone(),
            opponent: ev
                .lanes
                .iter()
                .find(|&(c, l)| *l == ev.role && ev.draft.enemies.contains(c))
                .map(|(&c, _)| ChampRef::from_id(c, &rec.champs)),
            region: cfg.probuilds_region.clone(),
        });
        let build = if stage == Stage::Locked {
            let enemies: HashMap<String, i32> = ev
                .lanes
                .iter()
                .filter(|&(&cid, _)| ev.draft.enemies.contains(&cid))
                .map(|(&cid, lane)| (lane.clone(), cid))
                .collect();
            let mut sorted_e: Vec<(String, i32)> = enemies.iter().map(|(l, &c)| (l.clone(), c)).collect();
            sorted_e.sort();
            let key = (ev.draft.my_locked, ev.role.clone(), tier.clone(), sorted_e, Vec::new());
            if let Some((ck, bev)) = &build_cache
                && *ck == key
            {
                Some(build_view(bev, &rec.champs, &rec.assets))
            } else {
                self_arc.clone().spawn_build(key, enemies, HashMap::new());
                None
            }
        } else {
            None
        };

        if self.render_seq.load(Ordering::SeqCst) != seq {
            return;
        }
        {
            let mut st = self.state.lock().unwrap();
            st.last_eval = Some(ev);
            st.last_odds = odds;
        }

        self.emit(ScreenUpdate::Client(ClientScreen {
            pro,
            header: header_for(Some(&rec), Some(&role), &tier, days),
            status: "active".into(),
            message: String::new(),
            detail: String::new(),
            stage,
            bans,
            picks: Some(picks),
            build,
            // Explore/Review stay reachable as extra tabs during the draft.
            explore: true,
            updated_hms: current_hms(),
            live_url,
            auto_copy_live_url,
        }));
    }

    /// Save the review for the pick just locked in: the board as it was at lock-in
    /// (`session.frozen`), not the current draft, scored against every candidate.
    async fn record_review(&self) {
        let (did, frozen, pickable, enemy_lanes) = {
            let st = self.state.lock().unwrap();
            (
                st.draft_id,
                st.session.frozen.clone(),
                st.session.pickable.clone(),
                st.session.enemy_lanes.clone(),
            )
        };
        let (Some(did), Some(frozen), Some(store), Some(rec)) =
            (did, frozen, self.store.clone(), self.get_rec())
        else {
            return;
        };
        let Some(role) = Recommender::role_for(&frozen) else {
            return;
        };
        // Lock-in follows a render, so the pool is normally cached; never fetch it from here.
        if !rec.has_pool(&role, None) {
            return;
        }
        let comfort = self.comfort_for(&role);
        let tier = rec.tier();
        let ev = match rec
            .evaluate_full(&frozen, pickable.as_ref(), Some(&enemy_lanes), &comfort, None)
            .await
        {
            Ok(ev) => ev,
            Err(e) => {
                warn!("review scoring failed: {e}");
                return;
            }
        };
        let record = build_review(&ev, &comfort, frozen.my_locked, &tier, SOURCE_LIVE);
        match serde_json::to_value(&record) {
            Ok(v) => {
                if let Err(e) = store.save_recs(did, "review", &v) {
                    warn!("saving review failed: {e}");
                }
            }
            Err(e) => warn!("encoding review failed: {e}"),
        }
    }

    /// Rebuild reviews for recent drafts that locked a champion but have none, from the saved
    /// LCU snapshots, scored with today's statistics. Returns how many were created. Slow (it may
    /// load stats pools): call it from a spawned task, never from the UI thread.
    pub async fn backfill_reviews(&self) -> usize {
        let (Some(store), Some(rec)) = (self.store.clone(), self.get_rec()) else {
            return 0;
        };
        // One backfill at a time, so two loads of the view cannot save the same draft twice.
        let _guard = self.backfill.lock().await;
        let live_draft = self.state.lock().unwrap().draft_id;
        let mut made = 0;
        for row in store.drafts_lacking_review(REVIEW_DRAFTS) {
            if Some(row.id) == live_draft {
                continue;
            }
            let Some(mut board) = decision_board(&store.snapshots(row.id)) else {
                continue;
            };
            if Recommender::role_for(&board).is_none()
                && let Some(r) = row.role.as_deref().filter(|r| LANES.contains(r))
            {
                board.my_position = r.to_string();
            }
            let Some(role) = Recommender::role_for(&board) else {
                continue;
            };
            let tier = rec.tier();
            let comfort = self.comfort_for(&role);
            let ev = match rec.evaluate_full(&board, None, None, &comfort, Some(&tier)).await {
                Ok(ev) => ev,
                Err(e) => {
                    warn!("replaying draft {}: {e}", row.id);
                    continue;
                }
            };
            let record = build_review(&ev, &comfort, row.my_champ, &tier, SOURCE_REPLAYED);
            if let Ok(v) = serde_json::to_value(&record)
                && store.save_recs(row.id, "review", &v).is_ok()
            {
                made += 1;
            }
        }
        if made > 0 {
            info!("rebuilt {made} draft review(s) from saved snapshots");
        }
        made
    }

    /// The recorded drafts, ready to render. Cheap: reads the store only.
    pub async fn review_list(&self) -> Result<ReviewListView, String> {
        let store = self
            .store
            .clone()
            .ok_or_else(|| "no draft history on this machine".to_string())?;
        let rec = self.get_rec().ok_or_else(|| "stats not ready".to_string())?;
        let cap = {
            let st = self.state.lock().unwrap();
            let mut c = crate::domain::config::ComfortConfig::default();
            c.apply(&st.cfg.comfort);
            c.cap
        };
        let rows = store.recent_reviews(REVIEW_DRAFTS);
        Ok(review_list_view(&rows, &rec.champs, cap, local_offset_secs()))
    }

    fn compute_odds(
        &self,
        self_arc: &Arc<Self>,
        rec: &Arc<Recommender>,
        ev: &Evaluation,
        cfg: &Config,
    ) -> Option<DraftOdds> {
        let (ours_ids, theirs_ids) = rec.odds_inputs(ev);
        if ours_ids.is_empty() && theirs_ids.is_empty() {
            return None;
        }
        let mut missing = Vec::new();
        let mut ours_owned: HashMap<String, (Arc<ChampStats>, bool)> = HashMap::new();
        let mut theirs_owned: HashMap<String, (Arc<ChampStats>, bool)> = HashMap::new();

        for (lane, (cid, tent)) in ours_ids {
            match rec.cached_lane_stats(cid, &lane) {
                None => missing.push((cid, lane)),
                Some(Some(st)) => {
                    ours_owned.insert(lane, (st, tent));
                }
                Some(None) => {}
            }
        }
        for (lane, (cid, tent)) in theirs_ids {
            match rec.cached_lane_stats(cid, &lane) {
                None => missing.push((cid, lane)),
                Some(Some(st)) => {
                    theirs_owned.insert(lane, (st, tent));
                }
                Some(None) => {}
            }
        }

        let pending = missing.len();
        if !missing.is_empty() {
            self_arc.clone().spawn_odds_stats(missing);
        }

        let ours_ref: HashMap<String, (&ChampStats, bool)> = ours_owned
            .iter()
            .map(|(l, (s, t))| (l.clone(), (s.as_ref(), *t)))
            .collect();
        let theirs_ref: HashMap<String, (&ChampStats, bool)> = theirs_owned
            .iter()
            .map(|(l, (s, t))| (l.clone(), (s.as_ref(), *t)))
            .collect();

        let mut odds = draft_odds(&ours_ref, &theirs_ref, cfg.k, &cfg.odds, cfg.tentative_factor);
        odds.known = ours_ref.len() + theirs_ref.len();
        odds.pending = pending;
        Some(odds)
    }

    fn spawn_pool(self: Arc<Self>, role: String, tier: String) {
        {
            let mut st = self.state.lock().unwrap();
            if !st.pool_loading.insert((tier.clone(), role.clone())) {
                return;
            }
        }
        tokio::spawn(async move {
            if let Some(rec) = self.get_rec() {
                let ctl_c = Arc::clone(&self);
                let _ = rec
                    .pool(&role, Some(&tier), move |msg| {
                        let st = ctl_c.state.lock().unwrap();
                        if st.session.stage().is_draft() {
                            drop(st);
                            ctl_c.show_status(&msg, "waiting");
                        }
                    })
                    .await;
            }
            self.state.lock().unwrap().pool_loading.remove(&(tier, role));
            self.render(Arc::clone(&self)).await;
        });
    }

    fn spawn_odds_stats(self: Arc<Self>, missing: Vec<(i32, String)>) {
        let need: Vec<(i32, String)> = {
            let mut st = self.state.lock().unwrap();
            let now = Instant::now();
            let filtered: Vec<_> = missing
                .into_iter()
                .filter(|n| {
                    !st.stats_pending.contains(n)
                        && st.stats_retry_at.get(n).is_none_or(|&t| t <= now)
                })
                .collect();
            for n in &filtered {
                st.stats_pending.insert(n.clone());
            }
            filtered
        };
        if need.is_empty() {
            return;
        }
        tokio::spawn(async move {
            if let Some(rec) = self.get_rec() {
                let mut set = tokio::task::JoinSet::new();
                for (cid, lane) in &need {
                    let r = Arc::clone(&rec);
                    let l = lane.clone();
                    let c = *cid;
                    set.spawn(async move { r.lane_stats(c, &l).await });
                }
                while set.join_next().await.is_some() {}

                let retry_at = Instant::now() + STATS_RETRY;
                let in_draft = {
                    let mut st = self.state.lock().unwrap();
                    for n in need {
                        if rec.cached_lane_stats(n.0, &n.1).is_none() {
                            st.stats_retry_at.insert(n.clone(), retry_at);
                        } else {
                            st.stats_retry_at.remove(&n);
                        }
                        st.stats_pending.remove(&n);
                    }
                    st.session.stage().is_draft()
                };
                if in_draft {
                    self.render(Arc::clone(&self)).await;
                }
            }
        });
    }

    fn spawn_build(
        self: Arc<Self>,
        key: BuildKey,
        enemies: HashMap<String, i32>,
        extra: HashMap<String, f64>,
    ) {
        {
            let mut st = self.state.lock().unwrap();
            if !st.build_pending.insert(key.clone()) {
                return;
            }
        }
        tokio::spawn(async move {
            if let Some(rec) = self.get_rec() {
                let bev = rec.build(key.0, &key.1, &enemies, &extra).await;
                let mut st = self.state.lock().unwrap();
                st.build_cache = Some((key.clone(), bev));
                st.build_pending.remove(&key);
            } else {
                self.state.lock().unwrap().build_pending.remove(&key);
            }
            self.render(Arc::clone(&self)).await;
        });
    }

    fn spawn_players(self: Arc<Self>) {
        let lockfile = {
            let mut st = self.state.lock().unwrap();
            if st.players_loading || st.players.is_some() {
                return;
            }
            if st.players_retry_at.is_some_and(|t| Instant::now() < t) {
                return;
            }
            st.players_loading = true;
            st.cfg.lockfile.clone()
        };
        tokio::spawn(async move {
            let result = self.load_players_async(&lockfile).await;
            let shown = {
                let mut st = self.state.lock().unwrap();
                st.players_loading = false;
                if st.session.stage() != Stage::Ingame {
                    return;
                }
                if result.is_none() {
                    st.players_retry_at = Some(Instant::now() + PLAYERS_RETRY);
                }
                st.players = result;
                st.ingame_shown
            };
            if shown {
                self.render(Arc::clone(&self)).await;
            }
        });
    }

    async fn load_players_async(&self, lockfile: &str) -> Option<(i64, Vec<PlayerStats>)> {
        let creds: LcuCreds = read_lockfile(Some(lockfile)).ok()?;
        let lcu = LcuClient::new(&creds);
        let client = Arc::new(PlayerClient::Live(lcu));

        let live_raw = {
            let mut lc = self.live_client.lock().await;
            if lc.is_none() {
                *lc = Some(LiveClient::new(Duration::from_millis(1500)));
            }
            lc.as_ref().unwrap().raw().await
        };
        let rec = self.get_rec();
        let (gid, refs) = game_refs(&client, live_raw.as_ref(), |name| {
            rec.as_ref().and_then(|r| r.champs.id_from_slug(name))
        })
        .await
        .ok()?;
        if refs.is_empty() {
            return None;
        }
        let use_opgg = self.state.lock().unwrap().cfg.opgg;
        let opgg = use_opgg.then(|| Arc::new(OpGG::new()));
        let reg = region(&client).await;
        let stats = load_all(client, refs, opgg, reg).await;
        info!("player stats: {} players ({} partial)", stats.len(), stats.iter().filter(|s| s.error).count());
        if stats.is_empty() { None } else { Some((gid, stats)) }
    }

    pub async fn on_phase(self: &Arc<Self>, phase: &str) {
        let events = {
            let mut st = self.state.lock().unwrap();
            if st.session.phase.as_deref() != Some(phase) {
                info!("gameflow phase: {phase}");
            }
            st.session.on_phase(phase)
        };
        self.handle(events, None).await;
    }

    pub async fn on_session(
        self: &Arc<Self>,
        session: Option<&serde_json::Value>,
        pickable: Option<HashSet<i32>>,
    ) {
        let (events, draft_id) = {
            let mut st = self.state.lock().unwrap();
            let evs = st.session.on_session(session, pickable);
            (evs, st.draft_id)
        };
        if let (Some(ses), Some(did), Some(store)) = (session, draft_id, &self.store) {
            if let Err(e) = store.snapshot(did, ses) {
                warn!("store snapshot failed: {e}");
            }
        }
        self.handle(events, session).await;
    }

    async fn handle(self: &Arc<Self>, events: Vec<Event>, session: Option<&serde_json::Value>) {
        if events.is_empty() {
            return;
        }
        let (
            stage,
            do_preload,
            do_sync,
            sync_delay,
            draft_started,
            locked_in,
            draft_ended,
            stream_start,
            stream_end,
        ) = {
            let mut st = self.state.lock().unwrap();
            let stage = st.session.stage();
            let has_phase = events.contains(&Event::Phase);
            let do_preload = has_phase
                && (stage.is_pre_draft() || matches!(stage, Stage::Idle | Stage::Postgame));
            let do_sync = has_phase && matches!(stage, Stage::Idle | Stage::Lobby | Stage::Postgame);
            let sync_delay = if stage == Stage::Postgame { 5.0 } else { 0.0 };
            let draft_started = events.contains(&Event::DraftStarted);
            let draft_ended = events.contains(&Event::DraftEnded);
            if draft_started {
                st.user_hidden = false;
                st.preload_msg.clear();
                st.last_odds = None;
                st.live_url = None;
            }
            if draft_ended {
                st.live_url = None;
            }
            let stream_ready = st.cfg.stream.enabled && !st.cfg.stream.endpoint.trim().is_empty();
            let stream_start = if draft_started && stream_ready {
                Some(st.cfg.stream.clone())
            } else {
                None
            };
            let stream_end = if draft_ended && st.cfg.stream.enabled {
                Some(st.cfg.stream.clone())
            } else {
                None
            };
            if has_phase {
                if stage != Stage::Ingame {
                    st.players = None;
                    st.players_retry_at = None;
                }
            }
            (
                stage,
                do_preload,
                do_sync,
                sync_delay,
                draft_started,
                events.contains(&Event::LockedIn),
                draft_ended,
                stream_start,
                stream_end,
            )
        };

        if let Some(stream_cfg) = stream_start {
            let tier = self.tier();
            self.spawn_stream_start(stream_cfg, tier);
        }

        if draft_started && let Some(store) = &self.store {
            // Stamp the draft with whoever is logged in now, even right after an account switch.
            let lockfile = self.state.lock().unwrap().cfg.lockfile.clone();
            if let Ok(creds) = read_lockfile(Some(&lockfile))
                && self.refresh_account(&LcuClient::new(&creds)).await
            {
                self.clone().start_sync(0.0);
            }
            let tier = self.tier();
            let role = {
                let st = self.state.lock().unwrap();
                st.session
                    .draft
                    .as_ref()
                    .and_then(|d| Recommender::role_for(d))
            };
            if let Ok(did) = store.start_draft(role.as_deref(), &tier) {
                self.state.lock().unwrap().draft_id = Some(did);
                if let Some(ses) = session {
                    let _ = store.snapshot(did, ses);
                }
            }
        }

        if events.contains(&Event::Phase) && stage == Stage::Ingame {
            self.clone().spawn_players();
        }
        if do_preload {
            self.clone().start_preload();
        }
        if do_sync {
            self.clone().start_sync(sync_delay);
        }

        self.render(Arc::clone(self)).await;

        if events.contains(&Event::DraftChanged) {
            self.spawn_stream_push();
            let (did, odds) = {
                let st = self.state.lock().unwrap();
                (st.draft_id, st.last_odds.clone())
            };
            if let (Some(did), Some(o), Some(store)) = (did, odds, &self.store) {
                let terms: Vec<_> = o
                    .terms
                    .iter()
                    .take(5)
                    .map(|t| {
                        json!({
                            "kind": t.kind,
                            "champions": t.champions,
                            "value": (t.value * 100.0).round() / 100.0,
                        })
                    })
                    .collect();
                let _ = store.save_recs(
                    did,
                    "odds",
                    &json!({
                        "odds": (o.win * 100.0).round() / 100.0,
                        "known": o.known,
                        "pending": o.pending,
                        "terms": terms,
                    }),
                );
            }
        }

        if locked_in {
            let (did, ev, my_locked) = {
                let mut st = self.state.lock().unwrap();
                if let Some(ev) = &st.last_eval {
                    st.last_role = ev.role.clone();
                }
                (
                    st.draft_id,
                    st.last_eval.clone(),
                    st.session.draft.as_ref().map_or(0, |d| d.my_locked),
                )
            };
            if let (Some(did), Some(ev), Some(store)) = (did, ev, &self.store) {
                let _ = store.update_draft(did, None, Some(my_locked), Some(&ev.role));
                let _ = store.save_recs(did, "locked", &json!({"role": ev.role}));
            }
            self.record_review().await;
        }

        if draft_ended {
            if let Some(stream_cfg) = stream_end {
                self.spawn_stream_end(stream_cfg);
            }
            let (did, ev) = {
                let mut st = self.state.lock().unwrap();
                let res = (st.draft_id, st.last_eval.clone());
                st.draft_id = None;
                st.last_eval = None;
                res
            };
            if let (Some(did), Some(store)) = (did, &self.store) {
                if let Some(ev) = ev {
                    let _ = store.save_recs(did, "final", &json!({"role": ev.role}));
                }
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                let _ = store.update_draft(did, Some(now), None, None);
            }
        }
    }

    fn current_stream_payload(&self) -> Option<(StreamConfig, StreamDraftPayload)> {
        let tier = self.tier();
        let st = self.state.lock().unwrap();
        if !st.cfg.stream.enabled || st.cfg.stream.endpoint.trim().is_empty() {
            return None;
        }
        let stage = st.session.stage();
        if !stage.is_draft() {
            return None;
        }
        let draft = st.session.draft.as_ref()?;
        let payload = StreamDraftPayload::from_draft(stage, &tier, draft, &st.session.enemy_lanes);
        Some((st.cfg.stream.clone(), payload))
    }

    fn spawn_stream_start(self: &Arc<Self>, stream_cfg: StreamConfig, tier: String) {
        let ctl = Arc::clone(self);
        tokio::spawn(async move {
            match ctl.streamer.start_room(&stream_cfg, &tier).await {
                Ok(url) => {
                    let still_in_draft = {
                        let mut st = ctl.state.lock().unwrap();
                        if st.session.stage().is_draft() {
                            st.live_url = Some(url);
                            true
                        } else {
                            false
                        }
                    };
                    if still_in_draft {
                        if let Some((cfg, payload)) = ctl.current_stream_payload() {
                            if let Err(e) = ctl.streamer.push_state(&cfg, &payload).await {
                                warn!("stream initial push_state failed: {e}");
                            }
                        }
                        ctl.render(Arc::clone(&ctl)).await;
                    } else if let Err(e) = ctl.streamer.end_room(&stream_cfg).await {
                        warn!("stream end_room after late start failed: {e}");
                    }
                }
                Err(e) => {
                    warn!("stream start_room failed: {e}");
                }
            }
        });
    }

    fn spawn_stream_push(self: &Arc<Self>) {
        if let Some((cfg, payload)) = self.current_stream_payload() {
            let streamer = Arc::clone(&self.streamer);
            tokio::spawn(async move {
                if let Err(e) = streamer.push_state(&cfg, &payload).await {
                    warn!("stream push_state failed: {e}");
                }
            });
        }
    }

    fn spawn_stream_end(self: &Arc<Self>, stream_cfg: StreamConfig) {
        let streamer = Arc::clone(&self.streamer);
        tokio::spawn(async move {
            if let Err(e) = streamer.end_room(&stream_cfg).await {
                warn!("stream end_room failed: {e}");
            }
        });
    }

    /// Points the store at the account logged into the client. Returns true when it changed
    /// from a different known account; that account's mastery is dropped and the sync throttle
    /// reset so the new account's data loads on the next sync.
    async fn refresh_account(&self, client: &LcuClient) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let Ok(r) = client.get("/lol-summoner/v1/current-summoner", None).await else {
            return false;
        };
        let puuid = match r.json::<serde_json::Value>().await {
            Ok(v) => v.get("puuid").and_then(|p| p.as_str()).unwrap_or_default().to_string(),
            Err(_) => return false,
        };
        let prev = store.account();
        if puuid.is_empty() || prev.as_deref() == Some(puuid.as_str()) {
            return false;
        }
        if let Err(e) = store.set_account(&puuid) {
            warn!("switching store account: {e}");
            return false;
        }
        save_ui_settings(|s| s.account = Some(puuid.clone()));
        if prev.is_none() {
            return false;
        }
        info!("League account changed; scoping history to the new account");
        let mut st = self.state.lock().unwrap();
        st.mastery.clear();
        st.synced_at = None;
        true
    }

    fn start_sync(self: Arc<Self>, delay_secs: f64) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let lockfile = {
            let mut st = self.state.lock().unwrap();
            if st.synced_at.is_some_and(|t| t.elapsed() < SYNC_EVERY) {
                return;
            }
            st.synced_at = Some(Instant::now());
            st.cfg.lockfile.clone()
        };
        tokio::spawn(async move {
            if delay_secs > 0.0 {
                tokio::time::sleep(Duration::from_secs_f64(delay_secs)).await;
            }
            if let Ok(creds) = read_lockfile(Some(&lockfile)) {
                let client = LcuClient::new(&creds);
                // Who is logged in decides whose games we store and whose mastery we load.
                self.refresh_account(&client).await;
                let m = fetch_mastery(&client).await;
                if !m.is_empty() {
                    self.state.lock().unwrap().mastery = m;
                }
                sync_history(&client, &store).await;
            }
        });
    }

    fn start_preload(self: Arc<Self>) {
        let Some(rec) = self.get_rec() else {
            return;
        };
        tokio::spawn(async move {
            let tier = rec.tier();
            let (stage, lockfile, usual) = {
                let st = self.state.lock().unwrap();
                let mut u = self
                    .store
                    .as_ref()
                    .map(|s| s.top_roles(5))
                    .unwrap_or_default();
                if !st.last_role.is_empty() && !u.contains(&st.last_role) {
                    u.insert(0, st.last_role.clone());
                }
                u.retain(|r| LANES.contains(&r.as_str()));
                (st.session.stage(), st.cfg.lockfile.clone(), u)
            };
            let roles = if stage.is_pre_draft() {
                if let Ok(creds) = read_lockfile(Some(&lockfile)) {
                    LcuClient::new(&creds).get_lobby_positions().await
                } else {
                    Vec::new()
                }
            } else {
                usual
            };
            let to_load: Vec<String> = {
                let mut st = self.state.lock().unwrap();
                let mut list = Vec::new();
                for r in roles {
                    if st.preloaded.insert((tier.clone(), r.clone())) {
                        list.push(r);
                    }
                }
                list
            };
            if to_load.is_empty() {
                return;
            }
            for role in &to_load {
                if rec.has_pool(role, Some(&tier)) {
                    continue;
                }
                let ctl_c = Arc::clone(&self);
                let _ = rec
                    .pool(role, Some(&tier), move |msg| {
                        let txt = format!("Preloading {}", msg.strip_prefix("Loading ").unwrap_or(&msg));
                        let mut st = ctl_c.state.lock().unwrap();
                        st.preload_msg = txt;
                        let render_now = st.session.stage().is_pre_draft() && st.notice.is_none();
                        drop(st);
                        if render_now {
                            let ctl_r = Arc::clone(&ctl_c);
                            tokio::spawn(async move {
                                ctl_r.render(Arc::clone(&ctl_r)).await;
                            });
                        }
                    })
                    .await;
            }
            {
                let mut st = self.state.lock().unwrap();
                st.preload_msg = format!("Stats ready: {}", to_load.join(", "));
            }
            if self.state.lock().unwrap().session.stage().is_pre_draft() {
                self.render(Arc::clone(&self)).await;
            }
        });
    }

    pub async fn toggle_ingame(self: &Arc<Self>) {
        let shown = {
            let mut st = self.state.lock().unwrap();
            st.ingame_shown = !st.ingame_shown;
            st.ingame_shown
        };
        info!("in-game panel {}", if shown { "on" } else { "off" });
        if shown {
            self.poll_live(None).await;
            self.render(Arc::clone(self)).await;
        }
    }

    pub async fn poll_live(self: &Arc<Self>, pre_data: Option<serde_json::Value>) -> bool {
        let data = match pre_data {
            Some(d) => Some(d),
            None => {
                let mut lc = self.live_client.lock().await;
                if lc.is_none() {
                    *lc = Some(LiveClient::new(Duration::from_millis(1500)));
                }
                lc.as_ref().unwrap().raw().await
            }
        };
        let g = data.as_ref().and_then(parse_live);
        let changed = {
            let mut st = self.state.lock().unwrap();
            let same = match (&st.live, &g) {
                (Some(a), Some(b)) => a.same_static_state(b),
                (None, None) => true,
                _ => false,
            };
            st.live = g.clone();
            !same
        };
        if changed {
            self.render(Arc::clone(self)).await;
        }
        g.is_some()
    }

    pub async fn live_loop(self: Arc<Self>) {
        loop {
            let (in_game, record_games, record_every, shown) = {
                let mut st = self.state.lock().unwrap();
                let ig = st.session.stage() == Stage::Ingame;
                if !ig {
                    st.recorder.end();
                }
                (ig, st.cfg.record_games, st.cfg.record_every, st.ingame_shown)
            };
            let mut data = None;
            if in_game && record_games {
                let due = self.state.lock().unwrap().recorder.due();
                if due {
                    let mut lc = self.live_client.lock().await;
                    if lc.is_none() {
                        *lc = Some(LiveClient::new(Duration::from_millis(1500)));
                    }
                    data = lc.as_ref().unwrap().raw().await;
                    if let Some(ref d) = data {
                        let mut st = self.state.lock().unwrap();
                        st.recorder.every = record_every;
                        st.recorder.save(d);
                    }
                }
            }
            if in_game && shown {
                self.poll_live(data).await;
            }
            tokio::time::sleep(LIVE_POLL).await;
        }
    }

    pub async fn set_enemy_lane(self: &Arc<Self>, champion_id: i32, lane: &str) {
        self.state
            .lock()
            .unwrap()
            .session
            .set_enemy_lane(champion_id, lane);
        self.spawn_stream_push();
        self.render(Arc::clone(self)).await;
    }

    pub async fn reload_config(self: &Arc<Self>, cfg: Config) {
        *self.lockfile_watch.write().await = cfg.lockfile.clone();
        if let Some(rec) = self.get_rec() {
            *rec.cfg.write().unwrap() = cfg.clone();
        }
        self.state.lock().unwrap().cfg = cfg;
        self.render(Arc::clone(self)).await;
    }

    pub fn fail(&self, message: &str) {
        self.state.lock().unwrap().notice = Some((message.to_string(), "error".into()));
        self.show_status(message, "error");
    }

    pub fn config_snapshot(&self) -> Config {
        self.state.lock().unwrap().cfg.clone()
    }

    /// The op.gg region for pro games (`probuilds_region`), without cloning the whole config.
    /// The competitive builds; starts loading them (off the UI thread) the first time.
    pub fn comp_builds(self: &Arc<Self>, ctx: &egui::Context) -> CompLoad {
        let Some(rec) = self.get_rec() else { return CompLoad::Loading };
        {
            let mut st = self.comp_builds.lock().unwrap();
            if !matches!(*st, CompLoad::NotLoaded) {
                return st.clone();
            }
            *st = CompLoad::Loading;
        }
        let path = rec.cfg.read().unwrap().pro.resolve_path().with_file_name("builds.json");
        let this = Arc::clone(self);
        let ctx = ctx.clone();
        tokio::task::spawn_blocking(move || {
            let state = if path.is_file() {
                match load_comp_builds(&path, &rec.champs, &rec.assets) {
                    Ok(b) => {
                        if !b.skipped_items.is_empty() {
                            warn!("competitive builds: items Data Dragon does not know: {}", b.skipped_items.join(", "));
                        }
                        CompLoad::Ready(Arc::new(b))
                    }
                    Err(e) => {
                        warn!("competitive builds unusable: {e}");
                        CompLoad::Unavailable(e)
                    }
                }
            } else {
                CompLoad::Unavailable(format!(
                    "No competitive builds at {}. Run scripts/pro_aggregate.py to make them.",
                    path.display()
                ))
            };
            *this.comp_builds.lock().unwrap() = state;
            ctx.request_repaint();
        });
        CompLoad::Loading
    }

    pub fn probuilds_region(&self) -> String {
        self.state.lock().unwrap().cfg.probuilds_region.clone()
    }
}

pub fn record_path_for(p: Option<PathBuf>) -> Option<PathBuf> {
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::champions::Champions;
    use crate::domain::ddragon::Assets;
    use crate::data::lolalytics::Lolalytics;

    #[tokio::test]
    async fn test_controller_records_draft() {
        let dir = std::env::temp_dir().join("draftly_test_ctl");
        let _ = std::fs::remove_dir_all(&dir);
        let store = Arc::new(Store::open(dir.join("s.sqlite")).unwrap());
        let (ctl, mut rx) = Controller::new(Config::default(), Some(store));

        let champs = Champions::from_json(&json!({"data": {"Thresh": {"key": "412", "id": "Thresh", "name": "Thresh", "image": {"full": "Thresh.png"}, "info": {"attack": 5, "magic": 6}, "tags": ["Support"]}}}), "1.0");
        let assets = Assets::default();
        let lola = Lolalytics::with_cache_dir("master_plus", 14, dir.join("cache"));
        let rec = Arc::new(Recommender::from_parts(Config::default(), champs, assets, lola, None));
        // Pre-populate support pool so render does not hit the network
        let mut pool = HashMap::new();
        pool.insert(
            412,
            ChampStats {
                champion_id: 412,
                lane: "support".into(),
                wr: 51.0,
                games: 10000,
                avg_wr: Some(50.0),
                matchups: HashMap::new(),
                synergies: HashMap::new(),
            },
        );
        rec.pools
            .write()
            .unwrap()
            .insert((TIER_BLENDED.into(), "support".into()), Arc::new(pool));
        *ctl.rec.lock().unwrap() = Some(rec);

        let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/session.json");
        let mut ses: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap();

        ctl.on_phase("ChampSelect").await;
        ctl.on_session(Some(&ses), None).await;
        let cur = rx.borrow_and_update().clone();
        match cur {
            ScreenUpdate::Client(c) => {
                assert!(c.picks.is_some());
                assert_eq!(c.header.role, "support");
            }
            _ => panic!("expected client screen"),
        }

        ses["actions"][1][2]["completed"] = json!(true);
        ses["actions"][1][2]["championId"] = json!(412);
        ctl.on_session(Some(&ses), None).await;
        ctl.on_phase("InProgress").await;
        let cur2 = rx.borrow_and_update().clone();
        match cur2 {
            ScreenUpdate::Client(c) => {
                assert!(c.picks.is_none());
                assert!(c.build.is_none());
            }
            _ => panic!("expected client screen"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Controller with a real temp-file store and a support pool holding only Thresh.
    fn review_harness(name: &str) -> (Arc<Controller>, Arc<Store>, PathBuf, serde_json::Value) {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let store = Arc::new(Store::open(dir.join("s.sqlite")).unwrap());
        let (ctl, _rx) = Controller::new(Config::default(), Some(Arc::clone(&store)));
        let champs = Champions::from_json(&json!({"data": {"Thresh": {"key": "412", "id": "Thresh", "name": "Thresh", "image": {"full": "Thresh.png"}, "info": {"attack": 5, "magic": 6}, "tags": ["Support"]}}}), "1.0");
        let lola = Lolalytics::with_cache_dir("master_plus", 14, dir.join("cache"));
        let rec = Arc::new(Recommender::from_parts(Config::default(), champs, Assets::default(), lola, None));
        let mut pool = HashMap::new();
        pool.insert(
            412,
            ChampStats {
                champion_id: 412,
                lane: "support".into(),
                wr: 51.0,
                games: 10000,
                avg_wr: Some(50.0),
                matchups: HashMap::new(),
                synergies: HashMap::new(),
            },
        );
        rec.pools
            .write()
            .unwrap()
            .insert((TIER_BLENDED.into(), "support".into()), Arc::new(pool));
        *ctl.rec.lock().unwrap() = Some(rec);
        let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/session.json");
        let ses = serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap();
        (ctl, store, dir, ses)
    }

    #[tokio::test]
    async fn test_lock_in_saves_review_of_the_frozen_board() {
        let (ctl, store, dir, open) = review_harness("draftly_test_ctl_review");
        let mut locked = open.clone();
        locked["actions"][1][2]["completed"] = json!(true);
        locked["actions"][1][2]["championId"] = json!(412);
        // a teammate (mid, cell 4) locks in only after the player did
        let mut later = locked.clone();
        later["myTeam"][4]["championId"] = json!(99);

        ctl.on_phase("ChampSelect").await;
        ctl.on_session(Some(&open), None).await;
        ctl.on_session(Some(&locked), None).await;
        ctl.on_session(Some(&later), None).await;

        let rows = store.recent_reviews(5);
        assert_eq!(rows.len(), 1);
        let review = rows[0].review.as_ref().expect("review saved at lock-in");
        assert_eq!(review.source, "live");
        assert_eq!(review.my_champ, 412);
        assert_eq!(review.role, "support");
        let allies: Vec<(i32, bool)> = review.allies.iter().map(|a| (a.champion_id, a.locked)).collect();
        assert!(allies.contains(&(222, true)));
        assert!(allies.contains(&(64, false)));
        assert!(!allies.iter().any(|a| a.0 == 99), "teammate who locked later is not on the board");
        assert!(!allies.iter().any(|a| a.0 == 412), "the player is not an ally of themselves");
        let mut enemies: Vec<i32> = review.enemies.iter().map(|e| e.champion_id).collect();
        enemies.sort();
        assert_eq!(enemies, vec![51, 111]);
        assert!(review.bans.contains(&157));
        assert_eq!(review.picked_rank, Some(1));
        assert_eq!(review.total, 1);
        let picked = review.options.iter().find(|o| o.champion_id == 412).unwrap();
        assert_eq!(picked.rank, 1);
        assert!((picked.anyone + picked.comfort - picked.score).abs() < 1e-9);
        // the existing marker row is still written alongside the review
        ctl.on_phase("InProgress").await;
        assert_eq!(store.recent_reviews(5)[0].draft.my_champ, 412);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_backfill_replays_saved_snapshots() {
        let (ctl, store, dir, open) = review_harness("draftly_test_ctl_backfill");
        let mut locked = open.clone();
        locked["actions"][1][2]["completed"] = json!(true);
        locked["actions"][1][2]["championId"] = json!(412);

        // a draft recorded before reviews existed: board, then lock-in
        let replay = store.start_draft(Some("support"), "master_plus").unwrap();
        store.snapshot(replay, &open).unwrap();
        store.snapshot(replay, &locked).unwrap();
        store.update_draft(replay, Some(1000.0), Some(412), Some("support")).unwrap();
        // a draft whose snapshots never show the player locking in
        let never = store.start_draft(Some("support"), "master_plus").unwrap();
        store.snapshot(never, &open).unwrap();
        store.update_draft(never, Some(1000.0), Some(412), Some("support")).unwrap();
        // a draft that was already locked in the first snapshot: no board to rebuild
        let no_board = store.start_draft(Some("support"), "master_plus").unwrap();
        store.snapshot(no_board, &locked).unwrap();
        store.update_draft(no_board, Some(1000.0), Some(412), Some("support")).unwrap();

        assert_eq!(ctl.backfill_reviews().await, 1);
        assert_eq!(ctl.backfill_reviews().await, 0, "nothing left to rebuild");

        let rows = store.recent_reviews(10);
        let by_id = |id: i64| rows.iter().find(|r| r.draft.id == id).unwrap();
        let r = by_id(replay).review.as_ref().expect("replayed review");
        assert_eq!(r.source, "replayed");
        assert_eq!(r.my_champ, 412);
        assert_eq!(r.picked_rank, Some(1));
        assert!(r.allies.iter().any(|a| a.champion_id == 222));
        assert!(by_id(never).review.is_none());
        assert!(by_id(no_board).review.is_none());

        let list = ctl.review_list().await.unwrap();
        assert_eq!(list.games.len(), 3);
        assert!(list.games.iter().find(|g| g.draft_id == replay).unwrap().replayed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
