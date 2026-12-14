//! Team composition trait analysis, archetype identities, and candidate comp-fit scoring.
//!
//! Per-champion traits come from the compiled-in `data/champion_traits.json` table (generated
//! and audited by `scripts/sync_champion_traits.py`), falling back to Data Dragon class tags
//! for brand-new champions not yet in the table.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

use super::champions::Champions;

const TRAITS_JSON: &str = include_str!("../../data/champion_traits.json");

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
pub struct ChampTraits {
    pub ranged: bool,
    pub frontline: bool,
    pub engage: bool,
    pub disengage: bool,
    pub dive: bool,
    pub backline_access: bool,
    pub waveclear: bool,
    pub depush: bool,
    pub poke: bool,
    pub splitpush: bool,
    pub cc: u8,
    pub peel: u8,
}

static TRAIT_TABLE: LazyLock<HashMap<String, ChampTraits>> = LazyLock::new(|| {
    serde_json::from_str(TRAITS_JSON).expect("data/champion_traits.json must be valid JSON")
});

fn trait_table() -> &'static HashMap<String, ChampTraits> {
    &TRAIT_TABLE
}

/// Conservative fallback from Data Dragon's broad tags for unmapped future champions.
pub fn infer_from_tags(tags: &[String]) -> ChampTraits {
    let has = |t: &str| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
    let tank = has("Tank");
    let support = has("Support");
    let mage = has("Mage");
    let marksman = has("Marksman");
    let assassin = has("Assassin");
    let fighter = has("Fighter");

    let ranged = (marksman || mage || support) && !tank && !fighter && !assassin;
    let frontline = tank || (fighter && !assassin);
    let engage = tank || (support && !marksman);
    let disengage = support || mage;
    let dive = assassin || fighter || tank;
    let backline_access = assassin || mage || marksman;
    let waveclear = mage || marksman || fighter;
    let depush = mage || marksman;
    let poke = mage || marksman;
    let splitpush = fighter && !support;
    let cc = if tank || support {
        2
    } else if mage || fighter {
        1
    } else {
        0
    };
    let peel = if support {
        2
    } else if tank || mage || fighter || marksman {
        1
    } else {
        0
    };

    ChampTraits {
        ranged,
        frontline,
        engage,
        disengage,
        dive,
        backline_access,
        waveclear,
        depush,
        poke,
        splitpush,
        cc,
        peel,
    }
}

pub fn traits_for(cid: i32, champs: &Champions) -> ChampTraits {
    if let Some(key) = champs.ddragon_key(cid)
        && let Some(&t) = trait_table().get(&key)
    {
        return t;
    }
    infer_from_tags(champs.tags(cid))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagTone {
    Good,
    Warn,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompTag {
    pub id: &'static str,
    pub label: String,
    pub detail: String,
    pub tone: TagTone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompIdentity {
    FrontToBack,
    Dive,
    PokeSiege,
    Protect,
    Splitpush,
    Pick,
}

impl CompIdentity {
    pub fn label(self) -> &'static str {
        match self {
            Self::FrontToBack => "Front-to-back",
            Self::Dive => "Dive",
            Self::PokeSiege => "Poke / Siege",
            Self::Protect => "Protect",
            Self::Splitpush => "Splitpush",
            Self::Pick => "Pick",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::FrontToBack => "Frontline + peel + ranged carries built for standard 5v5 teamfights.",
            Self::Dive => "Multiple dive and backline-access threats built to collapse on enemy carries.",
            Self::PokeSiege => "Ranged poke and waveclear built to wear enemies down before objectives.",
            Self::Protect => "High peel and protection centered around keeping ranged carries alive.",
            Self::Splitpush => "Strong sidelane pressure backed by enough engage/disengage for the rest of the team.",
            Self::Pick => "High CC and backline reach without a dedicated tank, looking for picks and skirmishes.",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CompSummary {
    pub count: usize,
    pub identities: Vec<CompIdentity>,
    pub tags: Vec<CompTag>,
    pub ranged: usize,
    pub melee: usize,
    pub frontline: usize,
    pub engage: usize,
    pub dive: usize,
    pub backline_access: usize,
    pub waveclear: usize,
    pub depush: usize,
    pub cc_total: u32,
    pub peel_score: u32,
    pub ad_share: f64,
    pub ap_share: f64,
    pub range_advantage: bool,
    pub good_siege: bool,
    pub good_splitpush: bool,
}

#[cfg(test)]
impl CompSummary {
    pub fn has_tag(&self, id: &str) -> bool {
        self.tags.iter().any(|t| t.id == id)
    }
}

/// Analyze up to 5 champions on a team (with optional lanes and enemies).
///
/// Lane is only needed to exclude `"jungle"` from waveclear (matching how lane waveclear
/// works in practice); empty lane strings are treated as non-jungle.
pub fn analyze_comp(
    team: &[(i32, &str)],
    enemies: &[(i32, &str)],
    champs: &Champions,
) -> CompSummary {
    let members: Vec<(i32, &str, ChampTraits)> = team
        .iter()
        .copied()
        .filter(|&(cid, _)| cid != 0)
        .take(5)
        .map(|(cid, lane)| (cid, lane, traits_for(cid, champs)))
        .collect();

    let n = members.len();
    if n == 0 {
        return CompSummary::default();
    }

    let mut ranged = 0usize;
    let mut melee = 0usize;
    let mut frontline = 0usize;
    let mut engage = 0usize;
    let mut disengage = 0usize;
    let mut dive = 0usize;
    let mut backline_access = 0usize;
    let mut waveclear = 0usize;
    let mut depush = 0usize;
    let mut poke = 0usize;
    let mut splitpush = 0usize;
    let mut cc_total = 0u32;
    let mut peel_raw = 0u32;
    let mut min_melee_eng_peel: Option<u32> = None;
    let mut min_melee_eng_name: Option<String> = None;
    let mut single_sp: Option<ChampTraits> = None;

    for &(cid, lane, t) in &members {
        if t.ranged {
            ranged += 1;
        } else {
            melee += 1;
        }
        if t.frontline {
            frontline += 1;
        }
        if t.engage {
            engage += 1;
        }
        if t.disengage {
            disengage += 1;
        }
        if t.dive {
            dive += 1;
        }
        if t.backline_access {
            backline_access += 1;
        }
        if t.waveclear && lane != "jungle" {
            waveclear += 1;
        }
        if t.depush {
            depush += 1;
        }
        if t.poke {
            poke += 1;
        }
        if t.splitpush {
            splitpush += 1;
            single_sp = Some(t);
        }
        cc_total += t.cc as u32;
        peel_raw += t.peel as u32;

        if !t.ranged && t.engage {
            let p = t.peel as u32;
            if min_melee_eng_peel.is_none_or(|cur| p < cur) {
                min_melee_eng_peel = Some(p);
                min_melee_eng_name = Some(champs.name(cid));
            }
        }
    }

    // One melee engager is busy engaging, so subtract the lowest-peel melee engager's peel.
    let peel_sub = min_melee_eng_peel.unwrap_or(0);
    let peel_score = peel_raw.saturating_sub(peel_sub);

    // Splitpush: 2+ splitpushers always work; 1 splitpusher works unless they are the sole engage or disengage.
    let good_splitpush = if splitpush >= 2 {
        true
    } else if splitpush == 1 {
        let s = single_sp.unwrap();
        (!s.engage || engage >= 2) && (!s.disengage || disengage >= 2)
    } else {
        false
    };

    let good_siege = ranged >= 3 && poke >= 1;

    // Enemy-relative range advantage: own ranged >= 3 vs enemy mostly melee (<= 1 ranged) with 0 engage.
    let enemy_members: Vec<ChampTraits> = enemies
        .iter()
        .copied()
        .filter(|&(cid, _)| cid != 0)
        .take(5)
        .map(|(cid, _)| traits_for(cid, champs))
        .collect();
    let enemy_ranged = enemy_members.iter().filter(|t| t.ranged).count();
    let enemy_engage = enemy_members.iter().filter(|t| t.engage).count();
    let range_advantage = ranged >= 3 && enemy_members.len() >= 3 && enemy_ranged <= 1 && enemy_engage == 0;

    let cids: Vec<i32> = members.iter().map(|m| m.0).collect();
    let (ad_share, ap_share) = champs.team_damage(&cids).unwrap_or((0.5, 0.5));

    let neg_tone = if n >= 4 { TagTone::Bad } else { TagTone::Warn };
    let mut tags = Vec::new();

    // --- Gaps / warnings first (only for n >= 3) ---
    if n >= 3 {
        if ap_share < 0.25 {
            tags.push(CompTag {
                id: "low_ap",
                label: "Low AP".into(),
                detail: format!(
                    "Estimated damage split is {}% AD / {}% AP — enemies can stack armor.",
                    (ad_share * 100.0).round() as i32,
                    (ap_share * 100.0).round() as i32
                ),
                tone: neg_tone,
            });
        } else if ad_share < 0.25 {
            tags.push(CompTag {
                id: "low_ad",
                label: "Low AD".into(),
                detail: format!(
                    "Estimated damage split is {}% AD / {}% AP — enemies can stack MR.",
                    (ad_share * 100.0).round() as i32,
                    (ap_share * 100.0).round() as i32
                ),
                tone: neg_tone,
            });
        }
        if frontline == 0 {
            tags.push(CompTag {
                id: "low_frontline",
                label: "No frontline".into(),
                detail: "No tank or durable frontliner to absorb damage and contest space.".into(),
                tone: neg_tone,
            });
        }
        if engage == 0 {
            tags.push(CompTag {
                id: "low_engage",
                label: "No engage".into(),
                detail: "No reliable initiation to start fights on your terms.".into(),
                tone: neg_tone,
            });
        }
        if peel_score <= 5 {
            let sub_note = match &min_melee_eng_name {
                Some(nm) if peel_sub > 0 => format!(" ({nm}'s {peel_sub} peel is spent engaging)"),
                _ => String::new(),
            };
            tags.push(CompTag {
                id: "low_peel",
                label: "Low peel".into(),
                detail: format!("Peel score {peel_score}/8 (low ≤ 5){sub_note} — carries are exposed to dive."),
                tone: neg_tone,
            });
        }
        if cc_total <= 7 {
            tags.push(CompTag {
                id: "low_cc",
                label: "Low CC".into(),
                detail: format!("Total CC rating {cc_total}/10 (low ≤ 7) — hard to lock down mobile targets."),
                tone: neg_tone,
            });
        }
        if waveclear == 0 {
            tags.push(CompTag {
                id: "low_waveclear",
                label: "No waveclear".into(),
                detail: "No laner with strong waveclear (junglers excluded).".into(),
                tone: neg_tone,
            });
        }
        if backline_access == 0 {
            tags.push(CompTag {
                id: "low_backline",
                label: "No backline".into(),
                detail: "Limited reach onto enemy carries behind a frontline.".into(),
                tone: neg_tone,
            });
        }
        if ranged <= 1 {
            tags.push(CompTag {
                id: "low_range",
                label: "Low range".into(),
                detail: format!("{melee} melee / {ranged} ranged — hard to siege or poke safely."),
                tone: neg_tone,
            });
        } else if melee <= 1 && !range_advantage {
            tags.push(CompTag {
                id: "low_melee",
                label: "Low melee".into(),
                detail: format!("{ranged} ranged / {melee} melee — vulnerable to hard engage."),
                tone: neg_tone,
            });
        }
        if depush == 0 {
            tags.push(CompTag {
                id: "low_depush",
                label: "Low depush".into(),
                detail: "No safe long-range waveclear to hold turrets against a siege.".into(),
                tone: TagTone::Warn,
            });
        }
    }

    // --- Strengths ---
    if range_advantage {
        tags.push(CompTag {
            id: "range_advantage",
            label: "Range adv.".into(),
            detail: format!("{ranged} ranged vs {enemy_ranged} enemy ranged with no enemy engage."),
            tone: TagTone::Good,
        });
    }
    if peel_score >= 8 {
        tags.push(CompTag {
            id: "good_peel",
            label: "Good peel".into(),
            detail: format!("Peel score {peel_score}/8 — strong protection for carries."),
            tone: TagTone::Good,
        });
    }
    if cc_total >= 10 {
        tags.push(CompTag {
            id: "good_cc",
            label: "Good CC".into(),
            detail: format!("Total CC rating {cc_total}/10 — strong crowd control chain."),
            tone: TagTone::Good,
        });
    }
    if frontline >= 1 {
        tags.push(CompTag {
            id: "good_frontline",
            label: "Frontline".into(),
            detail: format!("{frontline} frontliner{} to anchor fights.", if frontline == 1 { "" } else { "s" }),
            tone: TagTone::Good,
        });
    }
    if engage >= 1 {
        tags.push(CompTag {
            id: "good_engage",
            label: "Engage".into(),
            detail: format!("{engage} engage threat{} to force fights.", if engage == 1 { "" } else { "s" }),
            tone: TagTone::Good,
        });
    }
    if good_siege {
        tags.push(CompTag {
            id: "good_siege",
            label: "Siege".into(),
            detail: format!("{ranged} ranged champions with {poke} poke threat(s)."),
            tone: TagTone::Good,
        });
    }
    if good_splitpush {
        tags.push(CompTag {
            id: "good_splitpush",
            label: "Splitpush".into(),
            detail: format!("{splitpush} splitpusher(s) with team engage/disengage still covered."),
            tone: TagTone::Good,
        });
    }
    if waveclear >= 1 {
        tags.push(CompTag {
            id: "good_waveclear",
            label: "Waveclear".into(),
            detail: format!("{waveclear} laner(s) with strong waveclear."),
            tone: TagTone::Good,
        });
    }
    if dive >= 2 {
        tags.push(CompTag {
            id: "good_dive",
            label: "Dive".into(),
            detail: format!("{dive} dive champions able to collapse on the backline."),
            tone: TagTone::Good,
        });
    }

    // --- Archetype identities (for n >= 3) ---
    let mut identities = Vec::new();
    if n >= 3 {
        if frontline >= 1 && peel_score >= 6 && ranged >= 2 {
            identities.push(CompIdentity::FrontToBack);
        }
        if dive >= 2 && engage >= 1 && backline_access >= 2 {
            identities.push(CompIdentity::Dive);
        }
        if (ranged >= 4 && poke >= 2) || (ranged >= 3 && poke >= 3 && depush >= 2) {
            identities.push(CompIdentity::PokeSiege);
        }
        if peel_score >= 8 && ranged >= 2 {
            identities.push(CompIdentity::Protect);
        }
        if good_splitpush && (splitpush >= 2 || disengage >= 2) {
            identities.push(CompIdentity::Splitpush);
        }
        if identities.is_empty() && cc_total >= 8 && backline_access >= 2 {
            identities.push(CompIdentity::Pick);
        }
    }

    CompSummary {
        count: n,
        identities,
        tags,
        ranged,
        melee,
        frontline,
        engage,
        dive,
        backline_access,
        waveclear,
        depush,
        cc_total,
        peel_score,
        ad_share,
        ap_share,
        range_advantage,
        good_siege,
        good_splitpush,
    }
}

/// Configuration for structural team-comp scoring added onto empirical Stats:
/// `score = stats_score + effective_comp_weight(...) * comp_score`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CompConfig {
    /// Base multiplier on structural comp fit at 3 allies picked (scaled by draft stage & role).
    /// `0.0` disables comp-trait adjustment (pure empirical stats).
    pub weight: f64,
    /// Symmetric cap (in win-rate points) on the structural comp-trait score.
    pub cap: f64,
}

impl Default for CompConfig {
    fn default() -> Self {
        Self {
            weight: 0.65,
            cap: 2.0,
        }
    }
}

/// Effective multiplier on `comp_score` ramped by draft progress (allies picked) and role
/// (Top / Jungle / Support own frontline, engage, and peel more than Mid or Bot).
pub fn effective_comp_weight(
    base_weight: f64,
    allies_picked: usize,
    enemies_picked: usize,
    role: &str,
) -> f64 {
    if base_weight <= 0.0 || (allies_picked == 0 && enemies_picked == 0) {
        return 0.0;
    }
    let stage = match allies_picked {
        0 => 0.30,
        1 | 2 => 0.60,
        3 => 1.00,
        _ => 1.30,
    };
    let role_mult = match role {
        "bottom" | "adc" | "bot" => 0.60,
        "middle" | "mid" => 0.85,
        _ => 1.00,
    };
    (base_weight * stage * role_mult).clamp(0.0, 2.0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompReason {
    pub label: String,
    pub delta: f64,
}

#[derive(Debug, Clone, Default)]
pub struct CompFit {
    pub score: f64,
    pub reasons: Vec<CompReason>,
    pub after: CompSummary,
}

/// Score how well picking `candidate_id` in `my_lane` fits the current ally and enemy drafts.
///
/// Returns a signed score in win-rate-equivalent points (clamped to `[-cfg.cap, +cfg.cap]`),
/// explainable per-trait reasons, and the resulting `CompSummary` with the candidate included.
pub fn score_comp_fit(
    candidate_id: i32,
    my_lane: &str,
    allies: &[(i32, &str)],
    enemies: &[(i32, &str)],
    champs: &Champions,
    cfg: &CompConfig,
) -> CompFit {
    let mut team_after: Vec<(i32, &str)> = allies
        .iter()
        .copied()
        .filter(|&(cid, _)| cid != 0 && cid != candidate_id)
        .collect();
    team_after.push((candidate_id, my_lane));

    let after = analyze_comp(&team_after, enemies, champs);
    if allies.is_empty() && enemies.is_empty() {
        return CompFit {
            score: 0.0,
            reasons: Vec::new(),
            after,
        };
    }

    let before = analyze_comp(allies, enemies, champs);
    let enemy_comp = analyze_comp(enemies, &[], champs);
    let cand = traits_for(candidate_id, champs);
    let (cand_ad, cand_ap) = champs.damage(candidate_id);

    let n_after = after.count;
    let urgency = match n_after {
        0 | 1 => 0.35,
        2 => 0.55,
        3 => 0.75,
        4 => 0.90,
        _ => 1.0,
    };

    let enemy_heavy_dive = enemy_comp.dive >= 2 || (enemy_comp.engage >= 2 && enemy_comp.backline_access >= 2);
    let enemy_heavy_tank = enemy_comp.frontline >= 2;
    let enemy_heavy_range = enemy_comp.ranged >= 3;

    let mut reasons: Vec<CompReason> = Vec::new();
    let mut add = |label: &str, delta: f64| {
        if delta.abs() >= 0.05 {
            reasons.push(CompReason {
                label: label.to_string(),
                delta,
            });
        }
    };

    // 1. Damage balance (AD / AP)
    let tank_mult = if enemy_heavy_tank { 1.30 } else { 1.0 };
    if before.count >= 1 {
        if before.ap_share < 0.28 && cand_ap >= 0.55 {
            let lbl = if enemy_heavy_tank { "AP vs enemy tanks" } else { "Balances AP damage" };
            add(lbl, 0.55 * urgency * tank_mult);
        } else if before.ad_share < 0.28 && cand_ad >= 0.55 {
            let lbl = if enemy_heavy_tank { "AD vs enemy tanks" } else { "Balances AD damage" };
            add(lbl, 0.55 * urgency * tank_mult);
        }
        if n_after >= 3 && after.ap_share < 0.22 && cand_ap < 0.35 {
            let lbl = if enemy_heavy_tank { "All-AD vs tanks" } else { "All-AD comp" };
            add(lbl, -0.50 * urgency * tank_mult);
        } else if n_after >= 3 && after.ad_share < 0.22 && cand_ad < 0.35 {
            let lbl = if enemy_heavy_tank { "All-AP vs tanks" } else { "All-AP comp" };
            add(lbl, -0.50 * urgency * tank_mult);
        }
    } else if enemy_heavy_tank && cand_ap >= 0.6 {
        add("Magic threat vs tanks", 0.20);
    }

    // 2. Frontline
    if before.frontline == 0 && after.frontline >= 1 {
        add("Adds frontline", 0.60 * urgency);
    } else if n_after >= 4 && after.frontline == 0 {
        add("No frontline", -0.30 * urgency);
    }

    // 3. Engage
    if before.engage == 0 && after.engage >= 1 {
        add("Adds engage", 0.50 * urgency);
    } else if n_after >= 4 && after.engage == 0 {
        add("No engage", -0.25 * urgency);
    }

    // 4. Peel (accounts for melee-engager subtraction and enemy dive pressure)
    let dive_mult = if enemy_heavy_dive { 1.30 } else { 1.0 };
    let delta_peel = after.peel_score as i32 - before.peel_score as i32;
    if before.count >= 1 && before.peel_score <= 5 && after.peel_score >= 6 {
        let lbl = if enemy_heavy_dive { "Fixes peel vs dive" } else { "Fixes low peel" };
        add(lbl, 0.45 * urgency * dive_mult);
    } else if before.peel_score < 8 && after.peel_score >= 8 {
        let lbl = if enemy_heavy_dive { "Strong peel vs dive" } else { "Strong peel" };
        add(lbl, 0.35 * urgency * dive_mult);
    } else if delta_peel >= 2 {
        let lbl = if enemy_heavy_dive { "Adds peel vs dive" } else { "Adds peel" };
        add(lbl, 0.18 * urgency * dive_mult);
    } else if n_after >= 4 && after.peel_score <= 5 {
        let lbl = if enemy_heavy_dive { "Low peel vs dive" } else { "Low peel" };
        add(lbl, -0.28 * urgency * dive_mult);
    }

    // 5. Crowd control
    if before.count >= 1 && before.cc_total <= 7 && after.cc_total >= 8 {
        add("Fixes low CC", 0.38 * urgency);
    } else if before.cc_total < 10 && after.cc_total >= 10 {
        add("Strong CC", 0.25 * urgency);
    } else if cand.cc >= 2 && before.cc_total < 8 {
        add("Adds CC", 0.14 * urgency);
    } else if n_after >= 4 && after.cc_total <= 7 {
        add("Low CC", -0.24 * urgency);
    }

    // 6. Waveclear (non-jungle) & depush
    if my_lane != "jungle" {
        if before.waveclear == 0 && after.waveclear >= 1 {
            add("Adds waveclear", 0.36 * urgency);
        } else if n_after >= 4 && after.waveclear == 0 {
            add("No waveclear", -0.20 * urgency);
        }
    }
    if before.depush == 0 && after.depush >= 1 {
        let dep_bonus = if enemy_comp.good_siege { 0.30 } else { 0.18 };
        add("Adds depush", dep_bonus * urgency);
    }

    // 7. Backline access
    if before.backline_access == 0 && after.backline_access >= 1 {
        let ba_bonus = if enemy_heavy_range { 0.42 } else { 0.28 };
        add("Backline access", ba_bonus * urgency);
    } else if n_after >= 4 && after.backline_access == 0 {
        add("No backline access", -0.18 * urgency);
    }

    // 8. Range/melee balance & range advantage
    if !before.range_advantage && after.range_advantage {
        add("Range advantage", 0.38 * urgency);
    } else if n_after >= 4 && after.ranged <= 1 {
        add("Low range", -0.22 * urgency);
    } else if n_after >= 4 && after.melee <= 1 && !after.range_advantage {
        add("Low melee", -0.22 * urgency);
    }

    // 9. Archetype unlocks (siege / splitpush)
    if !before.good_siege && after.good_siege {
        add("Enables siege", 0.24 * urgency);
    }
    if !before.good_splitpush && after.good_splitpush {
        add("Enables splitpush", 0.24 * urgency);
    }

    reasons.sort_by(|a, b| b.delta.abs().total_cmp(&a.delta.abs()));
    let raw: f64 = reasons.iter().map(|r| r.delta).sum();
    let cap = cfg.cap.max(0.0);
    let score = if cap > 0.0 { raw.clamp(-cap, cap) } else { 0.0 };

    // If capped, scale reasons proportionally so displayed breakdown sums to `score`.
    if raw.abs() > cap && raw.abs() > 1e-9 {
        let factor = cap / raw.abs();
        for r in &mut reasons {
            r.delta *= factor;
        }
    }

    CompFit {
        score,
        reasons,
        after,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mock_champs() -> Champions {
        let data = json!({
            "data": {
                "Braum":      {"key": "201", "id": "Braum",      "name": "Braum",      "info": {"attack": 3, "magic": 4}, "tags": ["Support", "Tank"]},
                "Soraka":     {"key": "16",  "id": "Soraka",     "name": "Soraka",     "info": {"attack": 2, "magic": 7}, "tags": ["Support", "Mage"]},
                "Zyra":       {"key": "143", "id": "Zyra",       "name": "Zyra",       "info": {"attack": 4, "magic": 8}, "tags": ["Mage", "Support"]},
                "Malphite":   {"key": "54",  "id": "Malphite",   "name": "Malphite",   "info": {"attack": 5, "magic": 7}, "tags": ["Tank", "Fighter"]},
                "Shen":       {"key": "98",  "id": "Shen",       "name": "Shen",       "info": {"attack": 3, "magic": 3}, "tags": ["Tank"]},
                "Yorick":     {"key": "83",  "id": "Yorick",     "name": "Yorick",     "info": {"attack": 6, "magic": 4}, "tags": ["Fighter", "Tank"]},
                "Kennen":     {"key": "85",  "id": "Kennen",     "name": "Kennen",     "info": {"attack": 6, "magic": 7}, "tags": ["Mage", "Marksman"]},
                "Lux":        {"key": "99",  "id": "Lux",        "name": "Lux",        "info": {"attack": 2, "magic": 9}, "tags": ["Mage", "Support"]},
                "Aurora":     {"key": "893", "id": "Aurora",     "name": "Aurora",     "info": {"attack": 3, "magic": 8}, "tags": ["Mage", "Assassin"]},
                "MasterYi":   {"key": "11",  "id": "MasterYi",   "name": "Master Yi",  "info": {"attack": 10,"magic": 2}, "tags": ["Assassin", "Fighter"]},
                "Zed":        {"key": "238", "id": "Zed",        "name": "Zed",        "info": {"attack": 9, "magic": 2}, "tags": ["Assassin"]},
                "Caitlyn":    {"key": "51",  "id": "Caitlyn",    "name": "Caitlyn",    "info": {"attack": 8, "magic": 2}, "tags": ["Marksman"]},
                "Jinx":       {"key": "222", "id": "Jinx",       "name": "Jinx",       "info": {"attack": 9, "magic": 2}, "tags": ["Marksman"]},
                "Ashe":       {"key": "22",  "id": "Ashe",       "name": "Ashe",       "info": {"attack": 7, "magic": 2}, "tags": ["Marksman", "Support"]},
                "Janna":      {"key": "40",  "id": "Janna",      "name": "Janna",      "info": {"attack": 3, "magic": 7}, "tags": ["Support", "Mage"]},
                "Lucian":     {"key": "236", "id": "Lucian",     "name": "Lucian",     "info": {"attack": 8, "magic": 5}, "tags": ["Marksman"]},
                "Khazix":     {"key": "121", "id": "Khazix",     "name": "Kha'Zix",    "info": {"attack": 9, "magic": 3}, "tags": ["Assassin"]},
                "NewHero":    {"key": "999", "id": "NewHero",    "name": "NewHero",    "info": {"attack": 3, "magic": 7}, "tags": ["Tank", "Support"]}
            }
        });
        Champions::from_json(&data, "16.24.1")
    }

    #[test]
    fn embedded_trait_table_loads_all_entries_within_valid_bounds() {
        let tbl = trait_table();
        assert!(tbl.len() >= 170, "expected full roster, got {}", tbl.len());
        for (k, t) in tbl {
            assert!(t.cc <= 3, "{k} cc={} out of range", t.cc);
            assert!(t.peel <= 3, "{k} peel={} out of range", t.peel);
        }
    }

    #[test]
    fn unknown_champion_falls_back_to_ddragon_tags() {
        let champs = mock_champs();
        let t = traits_for(999, &champs);
        assert!(t.frontline);
        assert!(t.engage);
        assert_eq!(t.cc, 2);
        assert_eq!(t.peel, 2);
    }

    #[test]
    fn peeling_subtracts_lowest_melee_engager() {
        let champs = mock_champs();
        // Soraka(3) + Zyra(2) + Braum(3, melee+engage): Braum's 3 is subtracted -> 5 (low_peel)
        let szb = analyze_comp(&[(16, "support"), (143, "middle"), (201, "top")], &[], &champs);
        assert_eq!(szb.peel_score, 5);
        assert!(szb.has_tag("low_peel"));

        // Adding Malphite(1, melee+engage) drops subtraction from 3 to 1 -> 3+2+3+1 - 1 = 8 (good_peel)
        let szbm = analyze_comp(
            &[(16, "support"), (143, "middle"), (201, "top"), (54, "jungle")],
            &[],
            &champs,
        );
        assert_eq!(szbm.peel_score, 8);
        assert!(szbm.has_tag("good_peel"));
        assert!(!szbm.has_tag("low_peel"));
    }

    #[test]
    fn splitpush_preserves_team_engage_and_disengage() {
        let champs = mock_champs();
        // Master Yi (eng=0, dis=0) triggers alone
        assert!(analyze_comp(&[(11, "jungle")], &[], &champs).good_splitpush);
        // Shen (eng=1, dis=0) needs another engage (Kennen yes, Lux no)
        assert!(analyze_comp(&[(98, "top"), (85, "middle")], &[], &champs).good_splitpush);
        assert!(!analyze_comp(&[(98, "top"), (99, "middle")], &[], &champs).good_splitpush);
        // Yorick (eng=0, dis=1) needs another disengage (Lux yes, Kennen no)
        assert!(analyze_comp(&[(83, "top"), (99, "middle")], &[], &champs).good_splitpush);
        assert!(!analyze_comp(&[(83, "top"), (85, "middle")], &[], &champs).good_splitpush);
        // Aurora (eng=1, dis=1) needs BOTH another engage and another disengage
        assert!(!analyze_comp(&[(893, "middle"), (85, "top")], &[], &champs).good_splitpush);
        assert!(!analyze_comp(&[(893, "middle"), (99, "support")], &[], &champs).good_splitpush);
        assert!(analyze_comp(&[(893, "middle"), (85, "top"), (99, "support")], &[], &champs).good_splitpush);
        // 2 splitpushers always work (Shen + Yorick)
        assert!(analyze_comp(&[(98, "top"), (83, "jungle")], &[], &champs).good_splitpush);
    }

    #[test]
    fn jungle_excluded_from_waveclear() {
        let champs = mock_champs();
        let jg = analyze_comp(&[(99, "jungle"), (201, "support"), (54, "top")], &[], &champs);
        assert_eq!(jg.waveclear, 0);
        assert!(jg.has_tag("low_waveclear"));

        let mid = analyze_comp(&[(99, "middle"), (201, "support"), (54, "top")], &[], &champs);
        assert_eq!(mid.waveclear, 1);
        assert!(mid.has_tag("good_waveclear"));
    }

    #[test]
    fn range_advantage_suppresses_low_melee() {
        let champs = mock_champs();
        let ranged_team = [(51, "bottom"), (222, "top"), (22, "middle"), (99, "support")];
        let melee_no_eng = [(238, "middle"), (11, "jungle"), (121, "top")];
        let adv = analyze_comp(&ranged_team, &melee_no_eng, &champs);
        assert!(adv.range_advantage);
        assert!(adv.has_tag("range_advantage"));
        assert!(!adv.has_tag("low_melee"));

        // Adding enemy engage (Malphite) cancels range_advantage and restores low_melee
        let melee_with_eng = [(238, "middle"), (11, "jungle"), (54, "top")];
        let no_adv = analyze_comp(&ranged_team, &melee_with_eng, &champs);
        assert!(!no_adv.range_advantage);
        assert!(no_adv.has_tag("low_melee"));
    }

    #[test]
    fn comp_fit_rewards_filling_frontline_ap_and_peel_gaps() {
        let champs = mock_champs();
        let cfg = CompConfig::default();
        // All-AD, 0 frontline, 0 engage, low peel team: Zed + Kha'Zix + Lucian
        let allies = [(238, "middle"), (121, "jungle"), (236, "bottom")];
        let enemies = [(54, "top"), (201, "support")]; // tanky enemies

        let malph = score_comp_fit(54, "top", &allies, &enemies, &champs, &cfg);
        let master_yi = score_comp_fit(11, "top", &allies, &enemies, &champs, &cfg);
        assert!(
            malph.score > master_yi.score + 1.5,
            "Malphite ({:.2}) should strongly outscore Master Yi ({:.2}) in an all-AD 0-frontline comp",
            malph.score,
            master_yi.score
        );
        assert!(malph.reasons.iter().any(|r| r.label.contains("frontline")));
        assert!(master_yi.score < 0.0);
    }

    #[test]
    fn empty_board_comp_fit_is_neutral() {
        let champs = mock_champs();
        let fit = score_comp_fit(201, "support", &[], &[], &champs, &CompConfig::default());
        assert_eq!(fit.score, 0.0);
        assert!(fit.reasons.is_empty());
    }

    #[test]
    fn effective_weight_ramps_with_draft_stage_and_role() {
        assert_eq!(effective_comp_weight(0.65, 0, 0, "support"), 0.0);
        assert_eq!(effective_comp_weight(0.0, 3, 3, "support"), 0.0);
        let w0 = effective_comp_weight(0.65, 0, 2, "support");
        let w2 = effective_comp_weight(0.65, 2, 2, "support");
        let w3 = effective_comp_weight(0.65, 3, 3, "support");
        let w4 = effective_comp_weight(0.65, 4, 4, "support");
        assert!(w0 < w2 && w2 < w3 && w3 < w4, "{w0} < {w2} < {w3} < {w4}");
        let sup = effective_comp_weight(0.65, 3, 3, "support");
        let mid = effective_comp_weight(0.65, 3, 3, "middle");
        let bot = effective_comp_weight(0.65, 3, 3, "bottom");
        assert!(sup > mid && mid > bot, "{sup} > {mid} > {bot}");
    }
}
