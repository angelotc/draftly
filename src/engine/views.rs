use std::collections::{HashMap, HashSet};

use crate::domain::blind_report::BlindReportEntry;
use crate::domain::builds::{self, BuildOption, RunePage};
use crate::domain::champions::Champions;
use crate::domain::comp::{CompSummary, TagTone, analyze_comp};
use crate::domain::ddragon::{Assets, SHARD_ROWS};
use crate::domain::live::LiveGame;
use crate::domain::pro::{ProAnswer, ProData, TENTATIVE_N};
use crate::domain::players::PlayerStats;
use crate::domain::review::{MODE_BLIND, ReviewOption, ReviewRecord};
use crate::domain::scoring::{DraftOdds, LANES};
use crate::domain::state::Stage;
use crate::data::store::StoredReview;

use super::recommender::{BanEvaluation, BuildEvaluation, Evaluation};

/// What the header and the Explore report call the one tier the app serves.
const TIER_LABEL: &str = "All";

pub const LOW_DATA: f64 = 0.25;
pub const FLEX: f64 = 10.0;
const SUPPORT_QUEST_ITEMS: &[i32] = &[3865, 3866, 3867];
const SUPPORT_UPGRADES: &[i32] = &[3869, 3870, 3871, 3876, 3877];

fn is_support_item(id: i32) -> bool {
    SUPPORT_QUEST_ITEMS.contains(&id) || SUPPORT_UPGRADES.contains(&id)
}

pub fn stage_message(stage: Stage) -> &'static str {
    match stage {
        Stage::Idle => "Waiting for champ select...",
        Stage::Lobby => "In lobby - waiting for you to queue...",
        Stage::Queue => "In queue - waiting for a match...",
        Stage::Ready => "Match found!",
        Stage::Loading => "Game starting...",
        Stage::Ingame => "In game",
        Stage::Postgame => "Game over",
        _ => "",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChampRef {
    pub id: i32,
    pub name: String,
    pub icon: String,
}

impl ChampRef {
    pub fn from_id(cid: i32, champs: &Champions) -> Self {
        Self {
            id: cid,
            name: champs.name(cid),
            icon: champs.icon_url(cid),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HeaderView {
    pub role: String,
    pub tier: String,
    pub tier_id: String,
    /// The data window behind the tier, e.g. `Master+ last 14 days + 55 pro games 2026`.
    pub window: String,
}

#[derive(Debug, Clone)]
pub struct AllySlotView {
    pub champ: ChampRef,
    pub lane: String,
    pub tentative: bool,
    pub is_me: bool,
}

#[derive(Debug, Clone)]
pub struct EnemySlotView {
    pub champ: ChampRef,
    pub lane: String,
    pub manual: bool,
    pub flex: bool,
    pub rates: HashMap<String, i32>,
}

#[derive(Debug, Clone)]
pub struct ContribView {
    pub champ: ChampRef,
    pub kind: String,
    pub lane: String,
    pub delta: f64,
    pub games: u32,
    pub weighted: f64,
    pub tentative: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompIdentityView {
    pub label: &'static str,
    pub detail: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompTagView {
    pub id: &'static str,
    pub label: String,
    pub detail: String,
    pub tone: TagTone,
}

#[derive(Debug, Clone, Default)]
pub struct CompSummaryView {
    pub count: usize,
    pub identities: Vec<CompIdentityView>,
    pub tags: Vec<CompTagView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompReasonView {
    pub label: String,
    pub delta: f64,
}

fn comp_summary_view(s: &CompSummary) -> CompSummaryView {
    CompSummaryView {
        count: s.count,
        identities: s
            .identities
            .iter()
            .map(|id| CompIdentityView {
                label: id.label(),
                detail: id.detail(),
            })
            .collect(),
        tags: s
            .tags
            .iter()
            .map(|t| CompTagView {
                id: t.id,
                label: t.label.clone(),
                detail: t.detail.clone(),
                tone: t.tone,
            })
            .collect(),
    }
}

#[derive(Debug, Clone)]
pub struct RecView {
    pub rank: usize,
    pub champ: ChampRef,
    pub score: f64,
    pub stats_score: f64,
    pub comp_score: f64,
    pub comp_weight: f64,
    pub comp_reasons: Vec<CompReasonView>,
    pub comp_after: Option<CompSummaryView>,
    pub base: f64,
    pub contributions: Vec<ContribView>,
    /// The pros often answered the enemy laner with this champion.
    pub pro_answer: Option<ProAnswerTag>,
}

/// Why a pick carries the "Pro answer" tag: where it ranks among the pros' answers to the enemy laner.
#[derive(Debug, Clone)]
pub struct ProAnswerTag {
    /// 1-based rank among the answers, most-played first.
    pub rank: usize,
    /// How many different champions the pros answered with.
    pub of: usize,
    pub enemy: String,
    /// Share (0-100) of the enemy's answers.
    pub share: i32,
    /// Win rate shrunk toward 50 by `n / (n + 10)`.
    pub wr: f64,
    /// Win rate as played.
    pub raw_wr: f64,
    pub n: u32,
}

#[derive(Debug, Clone)]
pub struct CounterView {
    pub champ: ChampRef,
    pub delta: f64,
    pub games: u32,
}

#[derive(Debug, Clone)]
pub struct BlindView {
    pub rank: usize,
    pub champ: ChampRef,
    pub score: f64,
    pub stats_score: f64,
    pub strength: f64,
    pub value: f64,
    pub mean: f64,
    pub tail: f64,
    pub synergy: f64,
    pub comp_score: f64,
    pub comp_weight: f64,
    pub comp_reasons: Vec<CompReasonView>,
    pub coverage: i32,
    pub counters: Vec<CounterView>,
    /// The pros' blind-pick record, already included in `score` and `value`.
    pub pro_blind: Option<ProBlindView>,
}

#[derive(Debug, Clone)]
pub struct ProBlindView {
    /// Shrunk blind win rate over 50, percentage points.
    pub delta: f64,
    /// What it adds to the blind score.
    pub value: f64,
    /// Share (0-100) of the champion's pro picks made in the first pick phase.
    pub first_round: i32,
    /// Raw games picked blind.
    pub n: u32,
}

/// How the pros answered the enemy laner, shown while the user has not locked.
#[derive(Debug, Clone)]
pub struct AnswersView {
    pub enemy: ChampRef,
    pub rows: Vec<AnswerView>,
}

#[derive(Debug, Clone)]
pub struct AnswerView {
    pub champ: ChampRef,
    /// Share (0-100) of the enemy's answers.
    pub share: i32,
    /// Win rate shrunk toward 50 by `n / (n + 10)`.
    pub wr: f64,
    /// Win rate as played.
    pub raw_wr: f64,
    pub n: u32,
    /// Too few games to lean on; drawn dimmed.
    pub tentative: bool,
}

/// Most answers listed.
pub const ANSWERS_SHOWN: usize = 5;

#[derive(Debug, Clone)]
pub struct OddsReasonView {
    pub kind: String,
    pub label: String,
    pub value: f64,
    pub icons: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct OddsView {
    pub win: f64,
    pub known: usize,
    pub pending: usize,
    pub reasons: Vec<OddsReasonView>,
}

#[derive(Debug, Clone)]
pub struct PicksView {
    pub enemy_ad_pct: Option<i32>,
    pub note: String,
    pub locked: Option<ChampRef>,
    pub allies: Vec<AllySlotView>,
    pub enemies: Vec<EnemySlotView>,
    pub ally_comp: CompSummaryView,
    pub enemy_comp: CompSummaryView,
    pub comp_weight: f64,
    pub picks_shown: usize,
    pub bans: Vec<ChampRef>,
    pub blind: Vec<BlindView>,
    pub all_blind: Vec<BlindView>,
    pub recs: Vec<RecView>,
    pub all_recs: Vec<RecView>,
    pub odds: Option<OddsView>,
    /// What the pros answered your lane opponent with; `None` without that data or a pick to answer.
    pub answers: Option<AnswersView>,
}

#[derive(Debug, Clone)]
pub struct ThreatAgainstView {
    pub champ: ChampRef,
    pub delta: f64,
    pub games: u32,
    pub weighted: f64,
}

#[derive(Debug, Clone)]
pub struct ThreatView {
    pub champ: ChampRef,
    pub lane: String,
    pub score: f64,
    pub pick_rate: f64,
    pub strength: f64,
    pub against: Vec<ThreatAgainstView>,
}

#[derive(Debug, Clone)]
pub struct BansView {
    pub allies: Vec<AllySlotView>,
    pub bans: Vec<ChampRef>,
    pub picks: Vec<ChampRef>,
    pub threats: Vec<ThreatView>,
}

#[derive(Debug, Clone)]
pub struct PartView {
    pub id: i32,
    pub name: String,
    pub icon: String,
    pub plaintext: String,
    pub gold: i32,
    pub owned: bool,
}

#[derive(Debug, Clone)]
pub struct VsOptionView {
    pub champ: ChampRef,
    pub lane: String,
    pub delta: f64,
    pub weighted: f64,
    pub games: u32,
}

#[derive(Debug, Clone)]
pub struct OptionView {
    pub parts: Vec<PartView>,
    pub wr: f64,
    pub pr: f64,
    pub games: u32,
    pub best: bool,
    pub matchup: f64,
    pub has_vs: bool,
    pub yours: bool,
    pub vs: Vec<VsOptionView>,
}

#[derive(Debug, Clone)]
pub struct RuneNodeView {
    pub id: i32,
    pub name: String,
    pub icon: String,
    pub wr: Option<f64>,
    pub pr: Option<f64>,
    pub games: Option<u32>,
    pub matchup: f64,
    pub has_vs: bool,
    pub vs: Vec<VsOptionView>,
    pub chosen: bool,
}

#[derive(Debug, Clone)]
pub struct RunePageView {
    pub label: String,
    pub wr: f64,
    pub games: u32,
    pub small: bool,
    pub styles: Vec<RuneNodeView>,
    pub primary: Vec<RuneNodeView>,
    pub secondary: Vec<RuneNodeView>,
    pub shards: Vec<RuneNodeView>,
    pub win_shards: Vec<RuneNodeView>,
    pub tree_primary: Vec<Vec<RuneNodeView>>,
    pub tree_secondary: Vec<Vec<RuneNodeView>>,
    pub tree_shards: Vec<Vec<RuneNodeView>>,
}

#[derive(Debug, Clone)]
pub struct EnemyDamageView {
    pub name: String,
    pub icon: String,
    pub lane: String,
    pub physical: i32,
    pub magic: i32,
    pub true_dmg: i32,
}

#[derive(Debug, Clone)]
pub struct DamageSplitView {
    pub physical: i32,
    pub magic: i32,
    pub true_dmg: i32,
    pub enemies: Vec<EnemyDamageView>,
}

#[derive(Debug, Clone)]
pub struct BuildSectionView {
    pub key: String,
    pub title: String,
    pub state: String,
    pub options: Vec<OptionView>,
}

#[derive(Debug, Clone)]
pub struct SkillSummaryView {
    pub key: String,
    pub wr: f64,
    pub pr: f64,
    pub games: u32,
}

#[derive(Debug, Clone)]
pub struct BuildView {
    pub champ: ChampRef,
    pub empty: Option<String>,
    pub games: u32,
    pub wr: f64,
    pub lane: String,
    /// Where the build's data comes from when it is not the selected tier's ("" = the tier itself).
    pub source: String,
    pub opponents: Vec<(ChampRef, String, u32, f64)>,
    pub damage: Option<DamageSplitView>,
    pub pages: Vec<RunePageView>,
    pub keystones: Vec<RuneNodeView>,
    pub spells: Vec<OptionView>,
    pub skills: Vec<SkillSummaryView>,
    pub skill_order: String,
    pub items: Vec<BuildSectionView>,
}

#[derive(Debug, Clone)]
pub struct IngameBuildView {
    pub champ: Option<ChampRef>,
    pub level: i32,
    pub gold: i32,
    pub time_secs: i32,
    pub empty: Option<String>,
    /// (champion, lane, threat multiplier; 1.0 when neutral)
    pub opponents: Vec<(ChampRef, String, f64)>,
    pub damage: Option<DamageSplitView>,
    pub core: Vec<PartView>,
    pub next: Option<PartView>,
    pub sections: Vec<BuildSectionView>,
    pub skill_order: String,
    pub keystone: Option<RuneNodeView>,
}

#[derive(Debug, Clone)]
pub struct PlayerView {
    pub name: String,
    pub tag: String,
    pub me: bool,
    pub lane: String,
    pub champ: Option<ChampRef>,
    pub rank: String,
    pub tier: String,
    pub queue: String,
    pub rank_full: String,
    pub wr: Option<i32>,
    pub season_games: u32,
    pub wins: u32,
    pub champ_games: u32,
    pub champ_wr: Option<i32>,
    pub kda: Option<f64>,
    pub kills: Option<f64>,
    pub deaths: Option<f64>,
    pub assists: Option<f64>,
    pub champ_season_games: Option<u32>,
    pub champ_season_wr: Option<i32>,
    pub games: u32,
    pub recent: String,
    pub mastery: Option<u64>,
    pub tags: Vec<String>,
    pub error: bool,
}

#[derive(Debug, Clone)]
pub struct TeamView {
    pub side: String,
    pub label: String,
    pub players: Vec<PlayerView>,
    pub comp: CompSummaryView,
}

#[derive(Debug, Clone)]
pub struct ClientScreen {
    pub header: HeaderView,
    pub status: String,
    pub message: String,
    pub detail: String,
    pub stage: Stage,
    pub bans: Option<BansView>,
    pub picks: Option<PicksView>,
    pub build: Option<BuildView>,
    pub explore: bool,
    pub updated_hms: String,
    pub live_url: Option<String>,
    pub auto_copy_live_url: bool,
    /// Pro games to offer for the locked champion (None until the user's pick is locked).
    pub pro: Option<ProTarget>,
}

#[derive(Debug, Clone)]
pub struct GameScreen {
    pub header: HeaderView,
    pub status: String,
    pub build: Option<IngameBuildView>,
    pub build_note: String,
    pub teams: Option<Vec<TeamView>>,
    pub players_note: String,
    /// Pro games to offer for the champion being played.
    pub pro: Option<ProTarget>,
}

/// What the pro games panel looks up: the user's champion and role, and their lane opponent.
#[derive(Debug, Clone, PartialEq)]
pub struct ProTarget {
    pub champ: ChampRef,
    /// App lane name (top/jungle/middle/bottom/support).
    pub role: String,
    pub opponent: Option<ChampRef>,
    pub region: String,
}

#[derive(Debug, Clone)]
pub struct ExploreOppView {
    pub champ: ChampRef,
    pub pr: f64,
    pub d: f64,
    pub raw: Option<f64>,
    pub games: u32,
    pub tail: bool,
}

#[derive(Debug, Clone)]
pub struct ExploreChampView {
    pub champ: ChampRef,
    pub score: f64,
    pub base: f64,
    pub mean: f64,
    pub tail: f64,
    pub coverage: i32,
    pub opps: Vec<ExploreOppView>,
}

#[derive(Debug, Clone)]
pub struct ExploreReportView {
    pub role: String,
    pub tier: String,
    pub tier_label: String,
    pub window: String,
    pub champs: Vec<ExploreChampView>,
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn header_view(role: Option<&str>, tier: &str, window: &str) -> HeaderView {
    HeaderView {
        role: role.unwrap_or("").to_string(),
        tier: TIER_LABEL.to_string(),
        tier_id: tier.to_string(),
        window: window.to_string(),
    }
}

fn keep_row(index: usize, champion_id: i32, shown: usize, locked: i32) -> bool {
    index < shown || (locked != 0 && champion_id == locked)
}

pub fn picks_view(
    ev: &Evaluation,
    champs: &Champions,
    enemy_lanes: &HashMap<i32, String>,
    odds: Option<&DraftOdds>,
    picks_shown: usize,
    pro: Option<&ProData>,
) -> PicksView {
    // The enemy in the user's role, while the user has not locked: what pros answered it with.
    let enemy = ev
        .lanes
        .iter()
        .find(|&(c, l)| *l == ev.role && ev.draft.enemies.contains(c))
        .map(|(&c, _)| c)
        .filter(|_| ev.draft.my_locked == 0);
    let answered: Vec<ProAnswer> = match (pro, enemy) {
        (Some(p), Some(e)) => p.answers(&ev.role, e),
        _ => Vec::new(),
    };
    let answers = (!answered.is_empty()).then(|| AnswersView {
        enemy: ChampRef::from_id(enemy.unwrap_or(0), champs),
        rows: answered
            .iter()
            .take(ANSWERS_SHOWN)
            .map(|a| AnswerView {
                champ: ChampRef::from_id(a.champion_id, champs),
                share: (a.share * 100.0).round() as i32,
                wr: r2(a.shrunk_wr()),
                raw_wr: r2(a.wr),
                n: a.n,
                tentative: a.n < TENTATIVE_N,
            })
            .collect(),
    });
    let found = ev
        .recs
        .iter()
        .flat_map(|r| r.contributions.iter())
        .filter(|c| c.label == "vs")
        .count();
    let possible = ev.recs.len() * ev.draft.enemies.len();
    let note = if possible > 0 && (found as f64 / possible as f64) < LOW_DATA {
        "Few matchups at this tier: scores lean on overall win rate.".to_string()
    } else {
        String::new()
    };

    let enemies: Vec<EnemySlotView> = ev
        .draft
        .enemies
        .iter()
        .map(|&cid| {
            let rates = ev.enemy_rates.get(&cid).cloned().unwrap_or_default();
            let mut ranked: Vec<f64> = rates.values().copied().collect();
            ranked.sort_by(|a, b| b.total_cmp(a));
            let flex = ranked.len() > 1 && ranked[1] >= FLEX;
            let rounded_rates = LANES
                .iter()
                .map(|&l| (l.to_string(), rates.get(l).copied().unwrap_or(0.0).round() as i32))
                .collect();
            EnemySlotView {
                champ: ChampRef::from_id(cid, champs),
                lane: ev.lanes.get(&cid).cloned().unwrap_or_default(),
                manual: enemy_lanes.contains_key(&cid),
                flex,
                rates: rounded_rates,
            }
        })
        .collect();

    let allies: Vec<AllySlotView> = ev
        .draft
        .allies
        .iter()
        .filter(|s| s.champion_id != 0)
        .map(|s| AllySlotView {
            champ: ChampRef::from_id(s.champion_id, champs),
            lane: if s.position.is_empty() {
                ev.lanes.get(&s.champion_id).cloned().unwrap_or_default()
            } else {
                s.position.clone()
            },
            tentative: s.tentative,
            is_me: s.is_me,
        })
        .collect();

    let mut ban_ids: Vec<i32> = ev.draft.bans.iter().copied().collect();
    ban_ids.sort();
    let bans = ban_ids
        .into_iter()
        .map(|c| ChampRef::from_id(c, champs))
        .collect();

    let all_blind: Vec<BlindView> = ev
        .blind
        .iter()
        .enumerate()
        .map(|(rank, b)| BlindView {
            rank,
            champ: ChampRef::from_id(b.champion_id, champs),
            score: r2(b.score),
            stats_score: r2(b.stats_score),
            strength: r2(b.strength),
            value: r2(b.value),
            mean: r2(b.mean),
            tail: r2(b.tail),
            synergy: r2(b.synergy),
            comp_score: r2(b.comp_score),
            comp_weight: b.comp_weight,
            comp_reasons: b
                .comp_reasons
                .iter()
                .map(|cr| CompReasonView {
                    label: cr.label.clone(),
                    delta: r2(cr.delta),
                })
                .collect(),
            coverage: (b.coverage * 100.0).round() as i32,
            counters: b
                .counters
                .iter()
                .map(|&(cid, dl, g)| CounterView {
                    champ: ChampRef::from_id(cid, champs),
                    delta: r2(dl),
                    games: g,
                })
                .collect(),
            pro_blind: b.pro.map(|p| ProBlindView {
                delta: r2(p.delta),
                value: r2(p.value),
                first_round: (p.first_round * 100.0).round() as i32,
                n: p.n,
            }),
        })
        .collect();
    let blind: Vec<BlindView> = all_blind
        .iter()
        .enumerate()
        .filter(|(i, b)| keep_row(*i, b.champ.id, picks_shown, ev.draft.my_locked))
        .map(|(_, b)| b.clone())
        .collect();

    let all_recs: Vec<RecView> = ev
        .recs
        .iter()
        .enumerate()
        .map(|(rank, r)| {
            let mut cs = r.contributions.clone();
            cs.sort_by(|a, b| b.weighted.abs().total_cmp(&a.weighted.abs()));
            RecView {
                rank,
                champ: ChampRef::from_id(r.champion_id, champs),
                score: r2(r.score),
                stats_score: r2(r.stats_score),
                comp_score: r2(r.comp_score),
                comp_weight: r.comp_weight,
                comp_reasons: r
                    .comp_reasons
                    .iter()
                    .map(|cr| CompReasonView {
                        label: cr.label.clone(),
                        delta: r2(cr.delta),
                    })
                    .collect(),
                comp_after: r.comp_after.as_ref().map(comp_summary_view),
                base: r2(r.base),
                pro_answer: answered
                    .iter()
                    .position(|a| a.champion_id == r.champion_id && a.is_notable())
                    .map(|i| {
                        let a = &answered[i];
                        ProAnswerTag {
                            rank: i + 1,
                            of: answered.len(),
                            enemy: ChampRef::from_id(enemy.unwrap_or(0), champs).name,
                            share: (a.share * 100.0).round() as i32,
                            wr: r2(a.shrunk_wr()),
                            raw_wr: r2(a.wr),
                            n: a.n,
                        }
                    }),
                contributions: cs
                    .into_iter()
                    .map(|c| ContribView {
                        champ: ChampRef::from_id(c.champion_id, champs),
                        kind: c.label,
                        lane: c.lane,
                        delta: r2(c.delta),
                        games: c.games,
                        weighted: r2(c.weighted),
                        tentative: c.tentative,
                    })
                    .collect(),
            }
        })
        .collect();
    let recs: Vec<RecView> = all_recs
        .iter()
        .enumerate()
        .filter(|(i, r)| keep_row(*i, r.champ.id, picks_shown, ev.draft.my_locked))
        .map(|(_, r)| r.clone())
        .collect();

    let enemy_ad_pct = champs
        .team_damage(&ev.draft.enemies)
        .map(|(ad, _)| (ad * 100.0).round() as i32);

    let ally_slots: Vec<(i32, &str)> = allies
        .iter()
        .filter(|a| a.champ.id != 0)
        .map(|a| (a.champ.id, a.lane.as_str()))
        .collect();
    let enemy_slots: Vec<(i32, &str)> = enemies
        .iter()
        .filter(|e| e.champ.id != 0)
        .map(|e| (e.champ.id, e.lane.as_str()))
        .collect();
    let ally_comp = comp_summary_view(&analyze_comp(&ally_slots, &enemy_slots, champs));
    let enemy_comp = comp_summary_view(&analyze_comp(&enemy_slots, &ally_slots, champs));
    let comp_weight = recs.first().map_or(0.0, |r| r.comp_weight);

    PicksView {
        enemy_ad_pct,
        note,
        locked: if ev.draft.my_locked != 0 {
            Some(ChampRef::from_id(ev.draft.my_locked, champs))
        } else {
            None
        },
        allies,
        enemies,
        ally_comp,
        enemy_comp,
        comp_weight,
        picks_shown,
        bans,
        blind,
        all_blind,
        recs,
        all_recs,
        odds: odds.map(|o| odds_view(o, champs, 4)),
        answers,
    }
}

pub fn odds_view(o: &DraftOdds, champs: &Champions, top: usize) -> OddsView {
    let reasons = o
        .terms
        .iter()
        .take(top)
        .filter(|t| t.value.abs() >= 0.1)
        .map(|t| {
            let label = if t.kind == "strength" {
                format!(
                    "{} ({})",
                    champs.name(t.champions[0]),
                    t.lanes.first().map(String::as_str).unwrap_or("")
                )
            } else {
                let joiner = if t.kind == "matchup" { " vs " } else { " + " };
                t.champions
                    .iter()
                    .map(|&c| champs.name(c))
                    .collect::<Vec<_>>()
                    .join(joiner)
            };
            OddsReasonView {
                kind: t.kind.clone(),
                label,
                value: r2(t.value),
                icons: t.champions.iter().map(|&c| champs.icon_url(c)).collect(),
            }
        })
        .collect();

    OddsView {
        win: r1(o.win),
        known: o.known,
        pending: o.pending,
        reasons,
    }
}

pub fn bans_view(bev: &BanEvaluation, champs: &Champions) -> BansView {
    let allies = bev
        .draft
        .allies
        .iter()
        .filter(|s| s.champion_id != 0)
        .map(|s| AllySlotView {
            champ: ChampRef::from_id(s.champion_id, champs),
            lane: s.position.clone(),
            tentative: s.tentative,
            is_me: s.is_me,
        })
        .collect();
    let mut ban_ids: Vec<i32> = bev.draft.bans.iter().copied().collect();
    ban_ids.sort();
    let bans = ban_ids
        .into_iter()
        .map(|c| ChampRef::from_id(c, champs))
        .collect();
    let picks = bev
        .picks
        .iter()
        .map(|&c| ChampRef::from_id(c, champs))
        .collect();
    let threats = bev
        .threats
        .iter()
        .map(|t| {
            let mut ag = t.against.clone();
            ag.sort_by(|a, b| a.weighted.total_cmp(&b.weighted));
            ThreatView {
                champ: ChampRef::from_id(t.champion_id, champs),
                lane: t.lane.clone(),
                score: (t.score * 1000.0).round() / 1000.0,
                pick_rate: r1(t.pick_rate),
                strength: r2(t.strength),
                against: ag
                    .into_iter()
                    .map(|c| ThreatAgainstView {
                        champ: ChampRef::from_id(c.champion_id, champs),
                        delta: r2(c.delta),
                        games: c.games,
                        weighted: r2(c.weighted),
                    })
                    .collect(),
            }
        })
        .collect();

    BansView {
        allies,
        bans,
        picks,
        threats,
    }
}

pub fn damage_split(bev: Option<&BuildEvaluation>, champs: &Champions) -> Option<DamageSplitView> {
    let bev = bev?;
    if bev.damage.is_empty() {
        return None;
    }
    let pct = |d: &HashMap<String, f64>| -> (i32, i32, i32) {
        let sum: f64 = d.values().sum::<f64>().max(1.0);
        let p = (100.0 * d.get("physical").copied().unwrap_or(0.0) / sum).round() as i32;
        let m = (100.0 * d.get("magic").copied().unwrap_or(0.0) / sum).round() as i32;
        let t = (100.0 * d.get("true").copied().unwrap_or(0.0) / sum).round() as i32;
        (p, m, t)
    };
    let mut total = HashMap::new();
    let weight = |cid: i32| bev.threat.get(&cid).copied().unwrap_or(1.0);
    for key in ["physical", "magic", "true"] {
        let s: f64 = bev
            .damage
            .iter()
            .map(|(&cid, d)| d.get(key).copied().unwrap_or(0.0) * weight(cid))
            .sum();
        total.insert(key.to_string(), s);
    }
    let (tp, tm, tt) = pct(&total);
    let lanes: HashMap<i32, &str> = bev.opponents.iter().map(|(l, &c)| (c, l.as_str())).collect();
    let mut entries: Vec<(i32, &HashMap<String, f64>)> = bev.damage.iter().map(|(&c, d)| (c, d)).collect();
    entries.sort_by(|a, b| {
        let sa: f64 = a.1.values().sum();
        let sb: f64 = b.1.values().sum();
        sb.total_cmp(&sa)
    });
    let enemies = entries
        .into_iter()
        .map(|(cid, d)| {
            let (ep, em, et) = pct(d);
            EnemyDamageView {
                name: champs.name(cid),
                icon: champs.icon_url(cid),
                lane: lanes.get(&cid).copied().unwrap_or("").to_string(),
                physical: ep,
                magic: em,
                true_dmg: et,
            }
        })
        .collect();

    Some(DamageSplitView {
        physical: tp,
        magic: tm,
        true_dmg: tt,
        enemies,
    })
}

fn rune_node(
    key: &str,
    build: Option<&builds::Build>,
    assets: &Assets,
    champs: &Champions,
    chosen: bool,
) -> RuneNodeView {
    let rid = key.trim_end_matches('f').parse::<i32>().unwrap_or(0);
    let (id, name, icon) = assets.rune_info(rid);
    if let Some(o) = build.and_then(|b| b.runes.get(key)) {
        RuneNodeView {
            id,
            name,
            icon,
            wr: Some(r1(o.wr)),
            pr: Some(r1(o.pr)),
            games: Some(o.games),
            matchup: r2(o.matchup()),
            has_vs: !o.vs.is_empty(),
            vs: o
                .vs
                .iter()
                .map(|v| VsOptionView {
                    champ: ChampRef::from_id(v.enemy, champs),
                    lane: v.lane.clone(),
                    delta: r2(v.delta),
                    weighted: r2(v.weighted),
                    games: v.games,
                })
                .collect(),
            chosen,
        }
    } else {
        RuneNodeView {
            id,
            name,
            icon,
            wr: None,
            pr: None,
            games: None,
            matchup: 0.0,
            has_vs: false,
            vs: Vec::new(),
            chosen,
        }
    }
}

pub fn build_view(bev: &BuildEvaluation, champs: &Champions, assets: &Assets) -> BuildView {
    let champ = ChampRef::from_id(bev.champion_id, champs);
    let Some(b) = &bev.build else {
        return BuildView {
            champ,
            empty: Some("No build data for this champion and role at this tier.".into()),
            games: 0,
            wr: 0.0,
            lane: bev.role.clone(),
            source: bev.source.to_string(),
            opponents: Vec::new(),
            damage: damage_split(Some(bev), champs),
            pages: Vec::new(),
            keystones: Vec::new(),
            spells: Vec::new(),
            skills: Vec::new(),
            skill_order: String::new(),
            items: Vec::new(),
        };
    };

    let make_option = |o: &BuildOption, is_summoner: bool, best: Option<&BuildOption>| -> OptionView {
        let parts = o
            .ids()
            .into_iter()
            .map(|id| {
                if is_summoner {
                    let (pid, name, icon) = assets.summoner_info(id);
                    PartView {
                        id: pid,
                        name,
                        icon,
                        plaintext: String::new(),
                        gold: 0,
                        owned: false,
                    }
                } else {
                    let (pid, name, icon, plaintext) = assets.item_info(id);
                    let gold = assets.items.get(&id).map_or(0, |it| it.gold);
                    PartView {
                        id: pid,
                        name,
                        icon,
                        plaintext,
                        gold,
                        owned: false,
                    }
                }
            })
            .collect();
        OptionView {
            parts,
            wr: r1(o.wr),
            pr: r1(o.pr),
            games: o.games,
            best: best.is_some_and(|bk| bk.key == o.key),
            matchup: r2(o.matchup()),
            has_vs: !o.vs.is_empty(),
            yours: false,
            vs: o
                .vs
                .iter()
                .map(|v| VsOptionView {
                    champ: ChampRef::from_id(v.enemy, champs),
                    lane: v.lane.clone(),
                    delta: r2(v.delta),
                    weighted: r2(v.weighted),
                    games: v.games,
                })
                .collect(),
        }
    };

    let tree_rows = |pg: &RunePage, secondary: bool| -> Vec<Vec<RuneNodeView>> {
        let chosen = if secondary { &pg.secondary } else { &pg.primary };
        let style = chosen
            .first()
            .and_then(|r| assets.runes.get(r))
            .map(|r| r.style);
        let Some(all_rows) = style.and_then(|st| assets.trees.get(&st)) else {
            return Vec::new();
        };
        let rows = if secondary && all_rows.len() > 1 {
            &all_rows[1..]
        } else {
            &all_rows[..]
        };
        if rows.is_empty()
            || chosen
                .iter()
                .any(|c| !rows.iter().any(|row| row.contains(c)))
        {
            return Vec::new();
        }
        rows.iter()
            .map(|row| {
                row.iter()
                    .map(|&r| rune_node(&r.to_string(), Some(b), assets, champs, chosen.contains(&r)))
                    .collect()
            })
            .collect()
    };

    let shard_rows = |shards: &[i32]| -> Vec<Vec<RuneNodeView>> {
        let keys = builds::shard_keys(shards);
        shards
            .iter()
            .zip(keys)
            .enumerate()
            .map(|(i, (&sid, key))| {
                let row: Vec<i32> = if i < SHARD_ROWS.len() && SHARD_ROWS[i].contains(&sid) {
                    SHARD_ROWS[i].to_vec()
                } else {
                    vec![sid]
                };
                let sfx = &key[sid.to_string().len()..];
                row.into_iter()
                    .map(|r| rune_node(&format!("{r}{sfx}"), Some(b), assets, champs, r == sid))
                    .collect()
            })
            .collect()
    };

    let mut pages: Vec<RunePageView> = Vec::new();
    for (kind, label) in [("pick", "Most picked"), ("win", "Highest win rate")] {
        let Some(pg) = b.pages.get(kind) else {
            continue;
        };
        if kind == "win"
            && let Some(first) = pages.first_mut()
            && let Some(pick_pg) = b.pages.get("pick")
            && pg.primary == pick_pg.primary
            && pg.secondary == pick_pg.secondary
        {
            first.label = "Most picked · highest win rate".to_string();
            if pg.shards != pick_pg.shards {
                first.win_shards = builds::shard_keys(&pg.shards)
                    .into_iter()
                    .map(|k| rune_node(&k, Some(b), assets, champs, true))
                    .collect();
            }
            continue;
        }

        let mut styles = Vec::new();
        for rid in pg.primary.iter().take(1).chain(pg.secondary.iter().take(1)) {
            if let Some(r) = assets.runes.get(rid) {
                styles.push(rune_node(&r.style.to_string(), None, assets, champs, false));
            }
        }
        pages.push(RunePageView {
            label: label.to_string(),
            wr: r1(pg.wr),
            games: pg.games,
            small: pg.games < 300,
            styles,
            primary: pg
                .primary
                .iter()
                .map(|r| rune_node(&r.to_string(), Some(b), assets, champs, true))
                .collect(),
            secondary: pg
                .secondary
                .iter()
                .map(|r| rune_node(&r.to_string(), Some(b), assets, champs, true))
                .collect(),
            shards: builds::shard_keys(&pg.shards)
                .into_iter()
                .map(|k| rune_node(&k, Some(b), assets, champs, true))
                .collect(),
            win_shards: Vec::new(),
            tree_primary: tree_rows(pg, false),
            tree_secondary: tree_rows(pg, true),
            tree_shards: shard_rows(&pg.shards),
        });
    }

    let mut ks_opts: Vec<&BuildOption> = b
        .runes
        .iter()
        .filter(|(k, o)| {
            k.chars().all(|c| c.is_ascii_digit())
                && k.parse::<i32>()
                    .ok()
                    .and_then(|id| assets.runes.get(&id))
                    .is_some_and(|r| r.slot == 0)
                && o.pr >= 1.0
        })
        .map(|(_, o)| o)
        .collect();
    ks_opts.sort_by(|a, b| b.pr.total_cmp(&a.pr));
    let keystones = ks_opts
        .into_iter()
        .take(3)
        .map(|o| rune_node(&o.key, Some(b), assets, champs, false))
        .collect();

    let item_sections = [
        ("start", "Start"),
        ("core", "Core"),
        ("boots", "Boots"),
        ("item1", "Support item"),
        ("item2", "2nd item"),
        ("item3", "3rd item"),
        ("item4", "4th item"),
        ("item5", "5th item"),
    ];
    let mut items = Vec::new();
    for (key, mut title) in item_sections {
        let Some(opts) = b.sections.get(key) else {
            continue;
        };
        if opts.is_empty() {
            continue;
        }
        if key == "item1"
            && !opts
                .first()
                .is_some_and(|o| o.ids().into_iter().any(is_support_item))
        {
            title = "1st item";
        }
        let best = builds::best_vs(opts, 0.3);
        let mut shown: Vec<&BuildOption> = opts.iter().take(4).collect();
        if let Some(bo) = best
            && !shown.iter().any(|x| x.key == bo.key)
        {
            shown.push(bo);
        }
        items.push(BuildSectionView {
            key: key.to_string(),
            title: title.to_string(),
            state: String::new(),
            options: shown
                .into_iter()
                .map(|o| make_option(o, false, best))
                .collect(),
        });
    }

    let spells_list = b.sections.get("spells").map(Vec::as_slice).unwrap_or(&[]);
    let best_spell = builds::best_vs(spells_list, 0.3);
    let spells = spells_list
        .iter()
        .take(3)
        .map(|o| make_option(o, true, best_spell))
        .collect();

    let skills = b
        .sections
        .get("skills")
        .map(|s| {
            s.iter()
                .take(2)
                .map(|o| SkillSummaryView {
                    key: o.key.clone(),
                    wr: r1(o.wr),
                    pr: r1(o.pr),
                    games: o.games,
                })
                .collect()
        })
        .unwrap_or_default();

    let skill_order = b
        .sections
        .get("skill_order")
        .and_then(|s| s.first())
        .map(|o| {
            o.key
                .chars()
                .map(|ch| match ch {
                    '1' => 'Q',
                    '2' => 'W',
                    '3' => 'E',
                    '4' => 'R',
                    _ => '?',
                })
                .collect()
        })
        .unwrap_or_default();

    BuildView {
        champ,
        empty: None,
        games: b.games,
        wr: r1(b.wr),
        lane: bev.role.clone(),
        source: bev.source.to_string(),
        opponents: b
            .vs
            .iter()
            .map(|(e, l, g, w)| (ChampRef::from_id(*e, champs), l.clone(), *g, r1(*w)))
            .collect(),
        damage: damage_split(Some(bev), champs),
        pages,
        keystones,
        spells,
        skills,
        skill_order,
        items,
    }
}

fn owned_item(iid: i32, items: &HashSet<i32>, assets: &Assets) -> bool {
    if items.contains(&iid) {
        return true;
    }
    if is_support_item(iid) {
        return items.iter().copied().any(is_support_item);
    }
    if let Some(it) = assets.items.get(&iid)
        && it.tags.iter().any(|t| t == "Boots")
    {
        return items.iter().any(|&i| {
            i != 1001
                && assets
                    .items
                    .get(&i)
                    .is_some_and(|o| o.tags.iter().any(|t| t == "Boots"))
        });
    }
    false
}

fn extra_items(items: &HashSet<i32>, core: &[i32], assets: &Assets) -> Vec<i32> {
    let mut sorted: Vec<i32> = items.iter().copied().collect();
    sorted.sort();
    sorted
        .into_iter()
        .filter(|&iid| {
            if core.contains(&iid) || is_support_item(iid) {
                return false;
            }
            let Some(it) = assets.items.get(&iid) else {
                return false;
            };
            it.into.is_empty() && it.gold >= 1000 && !it.tags.iter().any(|t| t == "Boots")
        })
        .collect()
}

pub fn ingame_build_view(
    live: &LiveGame,
    bev: Option<&BuildEvaluation>,
    champs: &Champions,
    assets: &Assets,
) -> IngameBuildView {
    let champ = bev.map(|b| ChampRef::from_id(b.champion_id, champs));
    let Some(b) = bev.and_then(|x| x.build.as_ref()) else {
        return IngameBuildView {
            champ,
            level: live.level,
            gold: live.gold as i32,
            time_secs: live.game_time as i32,
            empty: Some("No build data for this champion and role.".into()),
            opponents: Vec::new(),
            damage: damage_split(bev, champs),
            core: Vec::new(),
            next: None,
            sections: Vec::new(),
            skill_order: String::new(),
            keystone: None,
        };
    };

    let owned: HashSet<i32> = live.items.iter().copied().collect();
    let make_item = |iid: i32| -> PartView {
        let (id, name, icon, plaintext) = assets.item_info(iid);
        let gold = assets.items.get(&iid).map_or(0, |it| it.gold);
        PartView {
            id,
            name,
            icon,
            plaintext,
            gold,
            owned: owned_item(iid, &owned, assets),
        }
    };
    let make_opt = |o: &BuildOption| -> OptionView {
        let mut vs_sorted = o.vs.clone();
        vs_sorted.sort_by(|a, b| b.weighted.abs().total_cmp(&a.weighted.abs()));
        OptionView {
            parts: o.ids().into_iter().map(make_item).collect(),
            wr: r1(o.wr),
            pr: r1(o.pr),
            games: o.games,
            best: false,
            matchup: r2(o.matchup()),
            has_vs: !o.vs.is_empty(),
            yours: false,
            vs: vs_sorted
                .into_iter()
                .filter(|v| v.weighted.abs() >= 0.05)
                .map(|v| VsOptionView {
                    champ: ChampRef::from_id(v.enemy, champs),
                    lane: v.lane,
                    delta: r2(v.delta),
                    weighted: r2(v.weighted),
                    games: v.games,
                })
                .collect(),
        }
    };
    let make_exact_opt = |o: &BuildOption| {
        let mut row = make_opt(o);
        for part in &mut row.parts {
            part.owned = owned.contains(&part.id);
        }
        row.yours = row.parts.iter().all(|part| part.owned);
        row
    };

    let cores = b.sections.get("core").map(Vec::as_slice).unwrap_or(&[]);
    let core = cores
        .iter()
        .enumerate()
        .max_by_key(|&(idx, o)| {
            let ids = o.ids();
            let own_cnt = ids.iter().filter(|&&i| owned_item(i, &owned, assets)).count();
            let exact_cnt = ids.iter().filter(|i| owned.contains(i)).count();
            (own_cnt, exact_cnt, std::cmp::Reverse(idx))
        })
        .map(|(_, o)| o);
    let path: Vec<PartView> = core
        .map(|c| c.ids().into_iter().map(make_item).collect())
        .unwrap_or_default();
    let nxt = path.iter().find(|p| !p.owned).cloned();

    let mut sections = Vec::new();
    if let Some(opts) = b.sections.get("item1") {
        let options: Vec<_> = opts
            .iter()
            .filter(|o| matches!(o.ids().as_slice(), [id] if SUPPORT_UPGRADES.contains(id)))
            .map(make_exact_opt)
            .collect();
        if !options.is_empty() {
            sections.push(BuildSectionView {
                key: "item1".into(),
                title: "Support upgrade".into(),
                state: String::new(),
                options,
            });
        }
    }

    let boots = b.sections.get("boots").map(Vec::as_slice).unwrap_or(&[]);
    if !boots.is_empty() && !boots.iter().any(|o| o.ids().iter().all(|i| owned.contains(i))) {
        let mut shown: Vec<&BuildOption> = boots.iter().take(3).collect();
        if let Some(extra_boot) = boots
            .iter()
            .skip(3)
            .find(|o| o.ids().iter().any(|i| owned.contains(i)))
        {
            shown.push(extra_boot);
        }
        let rows = shown.into_iter().map(make_exact_opt).collect();
        sections.push(BuildSectionView {
            key: "boots".into(),
            title: "Boots".into(),
            state: String::new(),
            options: rows,
        });
    }

    let core_ids = core.map(|c| c.ids()).unwrap_or_default();
    let extras = extra_items(&owned, &core_ids, assets);
    let mut unplaced = extras.clone();
    let mut next_marked = nxt.is_some();

    for (n, (key, title)) in [("item3", "3rd item"), ("item4", "4th item"), ("item5", "5th item")]
        .into_iter()
        .enumerate()
    {
        let opts = b.sections.get(key).map(Vec::as_slice).unwrap_or(&[]);
        if n < extras.len() {
            if let Some(mine) = opts
                .iter()
                .find(|o| o.ids().iter().any(|i| unplaced.contains(i)))
            {
                let mids = mine.ids();
                unplaced.retain(|i| !mids.contains(i));
            }
            continue;
        }
        let filtered: Vec<&BuildOption> = opts
            .iter()
            .filter(|o| !o.ids().iter().all(|i| owned_item(*i, &owned, assets)))
            .take(3)
            .collect();
        if !filtered.is_empty() {
            let state = if next_marked { "" } else { "next" };
            next_marked = true;
            sections.push(BuildSectionView {
                key: key.into(),
                title: title.into(),
                state: state.into(),
                options: filtered.into_iter().map(make_opt).collect(),
            });
        }
    }

    let skill_order = b
        .sections
        .get("skill_order")
        .and_then(|s| s.first())
        .map(|o| {
            o.key
                .chars()
                .map(|ch| match ch {
                    '1' => 'Q',
                    '2' => 'W',
                    '3' => 'E',
                    '4' => 'R',
                    _ => '?',
                })
                .collect()
        })
        .unwrap_or_default();

    let keystone = b
        .pages
        .get("pick")
        .and_then(|p| p.primary.first())
        .map(|&rid| rune_node(&rid.to_string(), Some(b), assets, champs, true));

    IngameBuildView {
        champ,
        level: live.level,
        gold: live.gold as i32,
        time_secs: live.game_time as i32,
        empty: None,
        opponents: b
            .vs
            .iter()
            .map(|(e, l, _, _)| {
                (
                    ChampRef::from_id(*e, champs),
                    l.clone(),
                    bev.and_then(|x| x.threat.get(e).copied()).unwrap_or(1.0),
                )
            })
            .collect(),
        damage: damage_split(bev, champs),
        core: path,
        next: nxt,
        sections,
        skill_order,
        keystone,
    }
}

fn tier_short(t: &str) -> &str {
    match t {
        "IRON" => "I",
        "BRONZE" => "B",
        "SILVER" => "S",
        "GOLD" => "G",
        "PLATINUM" => "P",
        "EMERALD" => "E",
        "DIAMOND" => "D",
        "MASTER" => "M",
        "GRANDMASTER" => "GM",
        "CHALLENGER" => "C",
        _ => "",
    }
}

fn roman_num(d: &str) -> &str {
    match d {
        "I" => "1",
        "II" => "2",
        "III" => "3",
        "IV" => "4",
        _ => "",
    }
}

fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
    }
}

pub fn players_view(stats: &[PlayerStats], champs: &Champions) -> Vec<TeamView> {
    let mine = stats
        .iter()
        .find(|s| s.r.as_ref().is_some_and(|r| r.is_me))
        .and_then(|s| s.r.as_ref().map(|r| r.team))
        .unwrap_or(100);
    let lane_idx = |pos: &str| -> usize {
        LANES.iter().position(|&l| l == pos).unwrap_or(LANES.len())
    };

    let mut teams = Vec::new();
    for (side, label) in [("ally", "Your team"), ("enemy", "Enemy team")] {
        let mut group: Vec<&PlayerStats> = stats
            .iter()
            .filter(|s| {
                let is_mine = s.r.as_ref().is_some_and(|r| r.team == mine);
                is_mine == (side == "ally")
            })
            .collect();
        group.sort_by(|a, b| {
            let ra = a.r.as_ref();
            let rb = b.r.as_ref();
            let la = lane_idx(ra.map_or("", |r| r.position.as_str()));
            let lb = lane_idx(rb.map_or("", |r| r.position.as_str()));
            la.cmp(&lb).then_with(|| {
                ra.map_or("", |r| r.name.as_str())
                    .to_lowercase()
                    .cmp(&rb.map_or("", |r| r.name.as_str()).to_lowercase())
            })
        });
        let players = group
            .into_iter()
            .map(|s| {
                let r = s.r.as_ref().expect("player ref");
                let rank = if s.tier.is_empty() {
                    String::new()
                } else {
                    format!("{}{} {} LP", tier_short(&s.tier), roman_num(&s.division), s.lp)
                };
                let season = s.losses.map_or(0, |l| s.wins + l);
                let rank_full = if s.tier.is_empty() {
                    "Unranked".to_string()
                } else {
                    format!("{} {} {} LP", title_case(&s.tier), s.division, s.lp)
                        .replace("  ", " ")
                };
                let recent: String = s
                    .recent
                    .iter()
                    .take(10)
                    .map(|&w| if w { 'W' } else { 'L' })
                    .collect();
                PlayerView {
                    name: r.name.clone(),
                    tag: r.tag.clone(),
                    me: r.is_me,
                    lane: r.position.clone(),
                    champ: (r.champion_id != 0).then(|| ChampRef::from_id(r.champion_id, champs)),
                    rank,
                    tier: s.tier.to_lowercase(),
                    queue: s.queue.clone(),
                    rank_full,
                    wr: (season > 0).then(|| (100.0 * s.wins as f64 / season as f64).round() as i32),
                    season_games: season,
                    wins: s.wins,
                    champ_games: s.champ_games,
                    champ_wr: (s.champ_games > 0)
                        .then(|| (100.0 * s.champ_wins as f64 / s.champ_games as f64).round() as i32),
                    kda: s.kda().map(r1),
                    kills: (s.champ_games > 0).then(|| r1(s.kills as f64 / s.champ_games as f64)),
                    deaths: (s.champ_games > 0).then(|| r1(s.deaths as f64 / s.champ_games as f64)),
                    assists: (s.champ_games > 0).then(|| r1(s.assists as f64 / s.champ_games as f64)),
                    champ_season_games: s.season_games,
                    champ_season_wr: s
                        .season_games
                        .filter(|&g| g > 0)
                        .map(|g| (100.0 * s.season_wins.unwrap_or(0) as f64 / g as f64).round() as i32),
                    games: s.games,
                    recent,
                    mastery: s.mastery,
                    tags: s.tags.clone(),
                    error: s.error,
                }
            })
            .collect();
        teams.push(TeamView {
            side: side.to_string(),
            label: label.to_string(),
            players,
            comp: CompSummaryView::default(),
        });
    }
    if teams.len() == 2 {
        fn slots(t: &TeamView) -> Vec<(i32, &str)> {
            t.players
                .iter()
                .filter_map(|p| p.champ.as_ref().map(|c| (c.id, p.lane.as_str())))
                .collect()
        }
        let a_slots = slots(&teams[0]);
        let e_slots = slots(&teams[1]);
        let a_comp = comp_summary_view(&analyze_comp(&a_slots, &e_slots, champs));
        let e_comp = comp_summary_view(&analyze_comp(&e_slots, &a_slots, champs));
        teams[0].comp = a_comp;
        teams[1].comp = e_comp;
    }
    teams
}

pub fn explore_report_view(
    report: &[BlindReportEntry],
    champs: &Champions,
    role: &str,
    tier: &str,
    window: &str,
) -> ExploreReportView {
    ExploreReportView {
        role: role.to_string(),
        tier: tier.to_string(),
        tier_label: TIER_LABEL.to_string(),
        window: window.to_string(),
        champs: report
            .iter()
            .map(|c| ExploreChampView {
                champ: ChampRef::from_id(c.id, champs),
                score: r2(c.score),
                base: r2(c.base),
                mean: r2(c.mean),
                tail: r2(c.tail),
                coverage: (c.coverage * 100.0).round() as i32,
                opps: c
                    .opps
                    .iter()
                    .map(|o| ExploreOppView {
                        champ: ChampRef::from_id(o.id, champs),
                        pr: r2(o.pr),
                        d: r2(o.d),
                        raw: o.raw.map(r2),
                        games: o.games,
                        tail: o.tail,
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// Rows of the options table shown for one reviewed game.
pub const REVIEW_TABLE_ROWS: usize = 8;

#[derive(Debug, Clone)]
pub struct ReviewOptionView {
    pub champ: ChampRef,
    pub rank: usize,
    pub score: f64,
    pub comfort: f64,
    pub anyone: f64,
    pub games: Option<u32>,
    pub wins: Option<u32>,
    pub mastery: Option<u64>,
    pub is_picked: bool,
    pub is_best_you: bool,
    pub is_best_anyone: bool,
}

#[derive(Debug, Clone)]
pub struct ReviewAllyView {
    pub champ: ChampRef,
    pub position: String,
    pub locked: bool,
}

#[derive(Debug, Clone)]
pub struct ReviewEnemyView {
    pub champ: ChampRef,
    pub lane: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReviewBoardView {
    pub blind: bool,
    pub allies: Vec<ReviewAllyView>,
    pub enemies: Vec<ReviewEnemyView>,
}

#[derive(Debug, Clone)]
pub struct ReviewGameView {
    pub draft_id: i64,
    pub date: String,
    pub role: String,
    pub champ: ChampRef,
    /// Some(true) = win, Some(false) = loss, None = no result yet.
    pub result: Option<bool>,
    /// Rebuilt from saved snapshots with today's statistics instead of recorded at lock-in.
    pub replayed: bool,
    /// None when no board was saved for this draft.
    pub board: Option<ReviewBoardView>,
    pub picked: Option<ReviewOptionView>,
    pub best_you: Option<ReviewOptionView>,
    pub best_anyone: Option<ReviewOptionView>,
    /// Table rows, best first: the top of the ranking plus the pick and the best for anyone.
    pub rows: Vec<ReviewOptionView>,
    /// Score the pick left on the table compared with the best for you (never negative).
    pub left: Option<f64>,
    pub took_best: bool,
    pub verdict: String,
    pub total: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ReviewSummaryView {
    /// Games whose pick could be scored.
    pub scored: usize,
    pub best_taken: usize,
    pub avg_left: f64,
    pub wins: usize,
    pub losses: usize,
}

#[derive(Debug, Clone)]
pub struct ReviewListView {
    pub games: Vec<ReviewGameView>,
    pub summary: ReviewSummaryView,
    /// Configured cap on the personal bonus included in "for you".
    pub cap: f64,
}

/// Anything closer than this to the best score counts as taking the best pick (it displays as 0.0).
const LEFT_EPS: f64 = 0.05;

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// "Mar 4" for a unix time shifted by `offset_secs` (local time zone).
pub fn date_label(secs: f64, offset_secs: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let local = secs as i64 + offset_secs;
    let (_, m, d) = civil_from_days(local.div_euclid(86_400));
    format!("{} {d}", MONTHS[(m - 1) as usize])
}

#[cfg(windows)]
pub fn local_offset_secs() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: the struct is plain data and is only written by the call.
    unsafe {
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let kind = GetTimeZoneInformation(&mut tz);
        let bias = tz.Bias + if kind == 2 { tz.DaylightBias } else { tz.StandardBias };
        -i64::from(bias) * 60
    }
}

#[cfg(not(windows))]
pub fn local_offset_secs() -> i64 {
    0
}

fn review_option_view(o: &ReviewOption, champs: &Champions) -> ReviewOptionView {
    ReviewOptionView {
        champ: ChampRef::from_id(o.champion_id, champs),
        rank: o.rank,
        score: o.score,
        comfort: o.comfort,
        anyone: o.anyone,
        games: o.games,
        wins: o.wins,
        mastery: o.mastery,
        is_picked: false,
        is_best_you: false,
        is_best_anyone: false,
    }
}

fn review_board_view(rec: &ReviewRecord, champs: &Champions) -> ReviewBoardView {
    ReviewBoardView {
        blind: rec.mode == MODE_BLIND,
        allies: rec
            .allies
            .iter()
            .map(|a| ReviewAllyView {
                champ: ChampRef::from_id(a.champion_id, champs),
                position: a.position.clone(),
                locked: a.locked,
            })
            .collect(),
        enemies: rec
            .enemies
            .iter()
            .map(|e| ReviewEnemyView {
                champ: ChampRef::from_id(e.champion_id, champs),
                lane: e.lane.clone(),
            })
            .collect(),
    }
}

pub fn review_game_view(row: &StoredReview, champs: &Champions, utc_offset_secs: i64) -> ReviewGameView {
    let d = &row.draft;
    let champ = ChampRef::from_id(d.my_champ, champs);
    let result = match d.result.as_deref() {
        Some("win") => Some(true),
        Some("loss") => Some(false),
        _ => None,
    };
    let mut view = ReviewGameView {
        draft_id: d.id,
        date: date_label(d.started, utc_offset_secs),
        role: d.role.clone().unwrap_or_default(),
        champ: champ.clone(),
        result,
        replayed: false,
        board: None,
        picked: None,
        best_you: None,
        best_anyone: None,
        rows: Vec::new(),
        left: None,
        took_best: false,
        verdict: "No board was saved for this game.".to_string(),
        total: 0,
    };
    let Some(rec) = &row.review else {
        return view;
    };
    view.replayed = rec.is_replayed();
    view.board = Some(review_board_view(rec, champs));
    view.total = rec.total;
    if view.role.is_empty() {
        view.role = rec.role.clone();
    }

    // Highest score first; on ties the better rank wins.
    let best_you = rec
        .options
        .iter()
        .min_by(|a, b| b.score.total_cmp(&a.score).then(a.rank.cmp(&b.rank)));
    let best_anyone = rec
        .options
        .iter()
        .min_by(|a, b| b.anyone.total_cmp(&a.anyone).then(a.rank.cmp(&b.rank)));
    let picked = rec.options.iter().find(|o| o.champion_id == rec.my_champ);

    let flag = |o: &ReviewOption| {
        let mut v = review_option_view(o, champs);
        v.is_picked = o.champion_id == rec.my_champ;
        v.is_best_you = best_you.is_some_and(|b| b.champion_id == o.champion_id);
        v.is_best_anyone = best_anyone.is_some_and(|b| b.champion_id == o.champion_id);
        v
    };
    view.picked = picked.map(&flag);
    view.best_you = best_you.map(&flag);
    view.best_anyone = best_anyone.map(&flag);

    let mut ranked: Vec<&ReviewOption> = rec.options.iter().collect();
    ranked.sort_by_key(|o| o.rank);
    view.rows = ranked
        .iter()
        .enumerate()
        .filter(|(i, o)| {
            *i < REVIEW_TABLE_ROWS
                || o.champion_id == rec.my_champ
                || best_anyone.is_some_and(|b| b.champion_id == o.champion_id)
        })
        .map(|(_, o)| flag(o))
        .collect();

    if let (Some(p), Some(b)) = (picked, best_you) {
        let left = (b.score - p.score).max(0.0);
        view.left = Some(left);
        view.took_best = left < LEFT_EPS;
        view.verdict = if view.took_best {
            format!("{} was your best available pick.", champ.name)
        } else {
            format!(
                "{} scored +{left:.1} better for you than {}.",
                champs.name(b.champion_id),
                champ.name
            )
        };
    } else {
        view.verdict = format!("{} has no data in this role at this tier.", champ.name);
    }
    view
}

pub fn review_list_view(
    rows: &[StoredReview],
    champs: &Champions,
    cap: f64,
    utc_offset_secs: i64,
) -> ReviewListView {
    let games: Vec<ReviewGameView> = rows
        .iter()
        .map(|r| review_game_view(r, champs, utc_offset_secs))
        .collect();
    let mut summary = ReviewSummaryView::default();
    let mut left_sum = 0.0;
    for g in &games {
        if g.board.is_none() {
            continue;
        }
        match g.result {
            Some(true) => summary.wins += 1,
            Some(false) => summary.losses += 1,
            None => {}
        }
        if let Some(left) = g.left {
            summary.scored += 1;
            left_sum += left;
            if g.took_best {
                summary.best_taken += 1;
            }
        }
    }
    if summary.scored > 0 {
        summary.avg_left = left_sum / summary.scored as f64;
    }
    ReviewListView { games, summary, cap }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::lcu::DraftState;
    use crate::domain::scoring::Recommendation;

    fn eval(n: i32, locked: i32) -> Evaluation {
        let recs = (1..=n)
            .map(|id| Recommendation {
                champion_id: id,
                score: (n - id) as f64,
                stats_score: (n - id) as f64,
                comp_score: 0.0,
                comp_weight: 0.0,
                comp_reasons: vec![],
                comp_after: None,
                base: 0.0,
                contributions: vec![],
            })
            .collect();
        Evaluation {
            draft: DraftState { my_locked: locked, ..Default::default() },
            role: "support".into(),
            recs,
            lanes: HashMap::new(),
            enemy_rates: HashMap::new(),
            blind: vec![],
        }
    }

    #[test]
    fn picks_view_truncates_to_picks_shown() {
        let v = picks_view(&eval(8, 0), &Champions::default(), &HashMap::new(), None, 3, None);
        let ids: Vec<i32> = v.recs.iter().map(|r| r.champ.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn picks_view_keeps_lower_ranked_locked_champion_with_true_rank() {
        let v = picks_view(&eval(8, 7), &Champions::default(), &HashMap::new(), None, 3, None);
        let rows: Vec<(i32, usize)> = v.recs.iter().map(|r| (r.champ.id, r.rank)).collect();
        assert_eq!(rows, vec![(1, 0), (2, 1), (3, 2), (7, 6)]);
    }

    fn opt(cid: i32, rank: usize, score: f64, comfort: f64) -> ReviewOption {
        ReviewOption {
            champion_id: cid,
            rank,
            score,
            comfort,
            anyone: score - comfort,
            vs: 0.0,
            with: 0.0,
            base: 0.0,
            games: None,
            wins: None,
            mastery: None,
        }
    }

    fn stored(id: i64, started: f64, champ: i32, result: Option<&str>, review: Option<ReviewRecord>) -> StoredReview {
        StoredReview {
            draft: crate::data::store::DraftRow {
                id,
                started,
                role: Some("support".into()),
                tier: Some("master_plus".into()),
                my_champ: champ,
                result: result.map(String::from),
                game_id: None,
            },
            review,
        }
    }

    fn record(champ: i32, options: Vec<ReviewOption>, source: &str) -> ReviewRecord {
        ReviewRecord {
            version: 1,
            source: source.into(),
            role: "support".into(),
            tier: "master_plus".into(),
            my_champ: champ,
            mode: "blind".into(),
            allies: vec![],
            enemies: vec![],
            bans: vec![],
            picked_rank: options.iter().find(|o| o.champion_id == champ).map(|o| o.rank),
            total: options.len(),
            options,
        }
    }

    #[test]
    fn review_view_finds_best_for_you_and_for_anyone() {
        // champion 3 is the best pick for anyone, 2 the best for this player (comfort), 1 was picked
        let rec = record(
            1,
            vec![opt(2, 1, 3.0, 1.5), opt(3, 2, 2.5, 0.0), opt(1, 3, 1.0, 0.2)],
            "live",
        );
        let g = review_game_view(&stored(1, 0.0, 1, Some("loss"), Some(rec)), &Champions::default(), 0);
        assert_eq!(g.picked.as_ref().unwrap().champ.id, 1);
        assert_eq!(g.best_you.as_ref().unwrap().champ.id, 2);
        assert_eq!(g.best_anyone.as_ref().unwrap().champ.id, 3);
        assert!((g.left.unwrap() - 2.0).abs() < 1e-9);
        assert!(!g.took_best);
        assert_eq!(g.verdict, "#2 scored +2.0 better for you than #1.");
        assert_eq!(g.result, Some(false));
        assert!(!g.replayed);
        let tags: Vec<(i32, bool, bool, bool)> = g
            .rows
            .iter()
            .map(|r| (r.champ.id, r.is_picked, r.is_best_you, r.is_best_anyone))
            .collect();
        assert_eq!(tags, vec![(2, false, true, false), (3, false, false, true), (1, true, false, false)]);
    }

    #[test]
    fn review_view_keeps_the_pick_below_the_table_cutoff() {
        let mut options: Vec<ReviewOption> =
            (1..=12).map(|i| opt(100 + i as i32, i, 10.0 - i as f64, 0.0)).collect();
        options.push(opt(7, 40, -5.0, 0.0));
        let g = review_game_view(&stored(1, 0.0, 7, None, Some(record(7, options, "live"))), &Champions::default(), 0);
        assert_eq!(g.rows.len(), REVIEW_TABLE_ROWS + 1);
        assert_eq!(g.rows.last().unwrap().champ.id, 7);
        assert_eq!(g.rows.last().unwrap().rank, 40);
        assert_eq!(g.result, None);
    }

    #[test]
    fn review_summary_counts_games_left_on_table_and_results() {
        let best = record(1, vec![opt(1, 1, 2.0, 0.0), opt(2, 2, 1.0, 0.0)], "live");
        let miss = record(2, vec![opt(1, 1, 3.0, 0.0), opt(2, 2, 1.0, 0.0)], "replayed");
        let unranked = record(9, vec![opt(1, 1, 3.0, 0.0)], "live");
        let rows = vec![
            stored(4, 400.0, 5, Some("win"), None),
            stored(3, 300.0, 9, Some("win"), Some(unranked)),
            stored(2, 200.0, 2, Some("loss"), Some(miss)),
            stored(1, 100.0, 1, Some("win"), Some(best)),
        ];
        let v = review_list_view(&rows, &Champions::default(), 1.5, 0);
        assert_eq!(v.cap, 1.5);
        assert_eq!(v.games.len(), 4);
        assert_eq!(v.summary.scored, 2);
        assert_eq!(v.summary.best_taken, 1);
        assert!((v.summary.avg_left - 1.0).abs() < 1e-9);
        // the game without a saved board does not count toward W-L
        assert_eq!((v.summary.wins, v.summary.losses), (2, 1));
        assert!(v.games[0].board.is_none());
        assert!(v.games[2].replayed);
        assert!(v.games[1].verdict.contains("no data"));
        assert!(v.games[3].took_best);
    }

    #[test]
    fn date_label_uses_the_offset() {
        // 2026-03-04 23:30 UTC
        let t = 1_772_667_000.0;
        assert_eq!(date_label(t, 0), "Mar 4");
        assert_eq!(date_label(t, 3600), "Mar 5");
    }

    #[test]
    fn ingame_support_upgrades_show_matchup_deltas_and_exact_ownership() {
        let raw = |lane, rows: &[[i32; 4]]| {
            serde_json::json!({
                "header": {"cid": 57, "lane": lane, "n": 1000, "wr": 50.0},
                "item1": rows,
            })
        };
        let mut build = builds::parse_build(&raw(
            "support",
            &[
                [3865, 50, 60, 600],
                [3876, 50, 20, 200],
                [3871, 50, 15, 150],
                [3190, 50, 5, 50],
            ],
        ))
        .unwrap();
        let matchup = builds::parse_build(&raw(
            "support",
            &[[3876, 54, 60, 300], [3871, 46, 40, 200]],
        ))
        .unwrap();
        builds::add_matchup(&mut build, &matchup, 89, "support", 1.0, 300.0, 20);
        let mut bev = BuildEvaluation {
            champion_id: 57,
            role: "support".into(),
            build: Some(build),
            opponents: HashMap::new(),
            damage: HashMap::new(),
            threat: HashMap::new(),
            source: "",
        };
        let mut live = LiveGame {
            champion: "Maokai".into(),
            role: "support".into(),
            level: 6,
            gold: 100.0,
            items: vec![3866],
            game_time: 600.0,
            allies: HashMap::new(),
            enemies: HashMap::new(),
            players: Vec::new(),
        };
        let view = |live: &LiveGame, bev: &BuildEvaluation| {
            ingame_build_view(live, Some(bev), &Champions::default(), &Assets::default())
        };
        let before_upgrade = view(&live, &bev);
        let options = &before_upgrade.sections[0].options;
        assert_eq!(before_upgrade.sections[0].title, "Support upgrade");
        assert_eq!(options.iter().map(|o| o.parts[0].id).collect::<Vec<_>>(), [3876, 3871]);
        assert!(options.iter().all(|o| o.has_vs && !o.yours && !o.parts[0].owned));
        assert_eq!(options[0].matchup, 2.0);
        assert_eq!(options[0].vs[0].champ.id, 89);
        assert_eq!(options[1].matchup, -1.6);

        live.items = vec![3871];
        let after_upgrade = view(&live, &bev);
        let options = &after_upgrade.sections[0].options;
        assert!(!options[0].yours && !options[0].parts[0].owned);
        assert!(options[1].yours && options[1].parts[0].owned);

        bev.build = builds::parse_build(&raw("top", &[[3190, 50, 100, 1000]]));
        live.items.clear();
        assert!(view(&live, &bev).sections.is_empty());
    }

    #[test]
    fn ingame_core_tie_breaks_toward_first_most_popular_option() {
        let mut sections = HashMap::new();
        let opt = |key: &str, pr: f64| BuildOption {
            key: key.into(),
            wr: 55.0,
            pr,
            games: 100,
            vs: Vec::new(),
        };
        sections.insert(
            "core".into(),
            vec![
                opt("3876_3009_3190", 14.0),
                opt("3871_6653_3158", 0.5),
            ],
        );
        let b = builds::Build {
            champion_id: 57,
            lane: "support".into(),
            wr: 53.0,
            games: 1000,
            pages: HashMap::new(),
            runes: HashMap::new(),
            sections,
            vs: Vec::new(),
        };
        let bev = BuildEvaluation {
            champion_id: 57,
            role: "support".into(),
            build: Some(b),
            opponents: HashMap::new(),
            damage: HashMap::new(),
            threat: HashMap::new(),
            source: "",
        };
        let live = LiveGame {
            champion: "Maokai".into(),
            role: "support".into(),
            level: 6,
            gold: 100.0,
            items: vec![3866, 1001],
            game_time: 600.0,
            allies: HashMap::new(),
            enemies: HashMap::new(),
            players: Vec::new(),
        };
        let view = ingame_build_view(&live, Some(&bev), &Champions::default(), &Assets::default());
        let ids: Vec<i32> = view.core.iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![3876, 3009, 3190]);
    }
}
