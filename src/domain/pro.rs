//! Pro (GRID) statistics blended into the Master+ numbers.
//!
//! `scripts/pro_aggregate.py` writes the aggregate this parses: per role, a tier-list row per
//! champion and, per champion, the win rate, games, matchups and synergies over a trailing window.
//! Champions are keyed by Data Dragon id, resolved from the aggregate's champion names.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use super::champions::Champions;
use super::scoring::{ChampStats, LANES, Pair, ProBlindSignal, TierRow};

/// Layout `from_json` reads; bump when the aggregator's output changes.
pub const SCHEMA: u32 = 1;
/// Every role has exactly one winner per game, so both sides average a 50% win rate.
pub const AVG_WR: f64 = 50.0;

#[derive(Debug, Clone, Default)]
pub struct ProData {
    pub games: u32,
    /// First and last game day of the window, `YYYY-MM-DD`.
    pub first_game: String,
    pub last_game: String,
    /// role -> champion -> tier-list row
    pub rows: HashMap<String, HashMap<i32, TierRow>>,
    /// role -> champion -> statistics
    pub champs: HashMap<String, HashMap<i32, ChampStats>>,
    /// Champion names in the file Data Dragon does not know; they are left out of every table.
    pub skipped: Vec<String>,
    /// role -> champion picked first -> the champions the opposing laner answered with.
    pub responses: HashMap<String, HashMap<i32, Vec<ProResponse>>>,
    /// role -> champion picked first -> `(weighted, raw)` times it was answered.
    pub response_totals: HashMap<String, HashMap<i32, (f64, u32)>>,
    /// role -> champion -> how the pros fared picking it before their lane opponent.
    pub blind: HashMap<String, HashMap<i32, ProBlindStats>>,
}

/// One answer to a first-picked laner: the response champion's win rate and sample.
#[derive(Debug, Clone, PartialEq)]
pub struct ProResponse {
    pub champion_id: i32,
    /// Recency-weighted win rate of the response champion, 0-100.
    pub wr: f64,
    /// Recency-weighted games.
    pub games: f64,
    /// Raw games.
    pub n: u32,
}

/// A response with its share of all the answers the first-picked champion got.
#[derive(Debug, Clone, PartialEq)]
pub struct ProAnswer {
    pub champion_id: i32,
    /// Weighted games over the first pick's weighted answered games, 0-1.
    pub share: f64,
    pub wr: f64,
    pub games: f64,
    pub n: u32,
}

impl ProAnswer {
    /// The win rate pulled toward 50 by `n / (n + 10)`: one lucky game must not read as 100%.
    pub fn shrunk_wr(&self) -> f64 {
        let n = f64::from(self.n);
        AVG_WR + (self.wr - AVG_WR) * n / (n + ANSWER_K)
    }

    /// Common and sampled enough to flag a recommendation as a pro answer.
    pub fn is_notable(&self) -> bool {
        self.share >= NOTABLE_SHARE && self.n >= NOTABLE_N
    }
}

/// Shrinkage constant of an answer's displayed win rate.
pub const ANSWER_K: f64 = 10.0;
/// Smallest share of the answers, and fewest raw games, for the "Pro answer" badge.
pub const NOTABLE_SHARE: f64 = 0.10;
pub const NOTABLE_N: u32 = 3;
/// Fewer raw games than this and an answer is shown dimmed as tentative.
pub const TENTATIVE_N: u32 = 3;

/// How the pros did with a champion when they picked it before their lane opponent.
#[derive(Debug, Clone, PartialEq)]
pub struct ProBlindStats {
    pub games: f64,
    pub n: u32,
    pub blind_games: f64,
    pub blind_n: u32,
    /// Weighted win rate (0-100) when picked first; `None` without such games.
    pub blind_wr: Option<f64>,
    /// Weighted share (0-1) of the champion's picks made in the first pick phase.
    pub first_round: f64,
}

impl ProData {
    /// The pros' blind-pick safety of `cid` in `role`: `(blind_wr - 50) * g / (g + k)` percentage
    /// points, `g` being the weighted blind games, times `weight` for the score. `None` without
    /// blind games.
    pub fn blind_signal(&self, role: &str, cid: i32, k: f64, weight: f64) -> Option<ProBlindSignal> {
        let b = self.blind.get(role)?.get(&cid)?;
        let wr = b.blind_wr?;
        if b.blind_games <= 0.0 {
            return None;
        }
        let delta = (wr - AVG_WR) * b.blind_games / (b.blind_games + k);
        Some(ProBlindSignal {
            delta,
            value: weight * delta,
            first_round: b.first_round,
            n: b.blind_n,
        })
    }

    /// What the pros answered `enemy` with in `role`, most-played first.
    pub fn answers(&self, role: &str, enemy: i32) -> Vec<ProAnswer> {
        let total = self
            .response_totals
            .get(role)
            .and_then(|m| m.get(&enemy))
            .map_or(0.0, |t| t.0);
        let Some(list) = self.responses.get(role).and_then(|m| m.get(&enemy)) else {
            return Vec::new();
        };
        let mut out: Vec<ProAnswer> = list
            .iter()
            .map(|r| ProAnswer {
                champion_id: r.champion_id,
                share: if total > 0.0 { (r.games / total).min(1.0) } else { 0.0 },
                wr: r.wr,
                games: r.games,
                n: r.n,
            })
            .collect();
        out.sort_by(|a, b| b.games.total_cmp(&a.games));
        out
    }

    pub fn from_json(v: &Value, champs: &Champions) -> Result<Self, String> {
        let raw = Raw::deserialize(v).map_err(|e| format!("pro data is malformed: {e}"))?;
        if raw.schema != SCHEMA {
            return Err(format!("pro data schema {}, expected {SCHEMA}", raw.schema));
        }
        if raw.games == 0 {
            return Err("pro data has no games".to_string());
        }
        if raw.first_game.len() < 7 || raw.last_game.len() < 7 {
            return Err("pro data has bad dates".to_string());
        }
        let mut skipped = Vec::new();
        let (mut rows, mut champs_out) = (HashMap::new(), HashMap::new());
        for lane in LANES {
            let mut lane_rows = HashMap::new();
            if let Some(by_name) = raw.rows.get(*lane) {
                for (name, r) in by_name {
                    if let Some(cid) = resolve(champs, name, &mut skipped) {
                        lane_rows.insert(
                            cid,
                            TierRow {
                                pr: r.pr,
                                games: r.games,
                                avg_wr_delta: r.avg_wr_delta,
                            },
                        );
                    }
                }
            }
            let mut lane_champs = HashMap::new();
            if let Some(by_name) = raw.champs.get(*lane) {
                for (name, c) in by_name {
                    let Some(cid) = resolve(champs, name, &mut skipped) else {
                        continue;
                    };
                    lane_champs.insert(
                        cid,
                        ChampStats {
                            champion_id: cid,
                            lane: (*lane).to_string(),
                            wr: c.wr,
                            games: c.games,
                            avg_wr: Some(AVG_WR),
                            matchups: pairs(champs, &c.matchups, &mut skipped),
                            synergies: pairs(champs, &c.synergies, &mut skipped),
                        },
                    );
                }
            }
            rows.insert((*lane).to_string(), lane_rows);
            champs_out.insert((*lane).to_string(), lane_champs);
        }
        let (mut responses, mut response_totals, mut blind) = (HashMap::new(), HashMap::new(), HashMap::new());
        for lane in LANES {
            let mut lane_resp = HashMap::new();
            for (first, by_name) in raw.responses.get(*lane).into_iter().flatten() {
                let Some(first) = resolve(champs, first, &mut skipped) else {
                    continue;
                };
                let mut list = Vec::new();
                for (name, RawResponse(wr, games, n)) in by_name {
                    if let Some(cid) = resolve(champs, name, &mut skipped) {
                        list.push(ProResponse { champion_id: cid, wr: *wr, games: *games, n: *n });
                    }
                }
                lane_resp.insert(first, list);
            }
            let mut lane_totals = HashMap::new();
            for (name, RawTotal(games, n)) in raw.response_totals.get(*lane).into_iter().flatten() {
                if let Some(cid) = resolve(champs, name, &mut skipped) {
                    lane_totals.insert(cid, (*games, *n));
                }
            }
            let mut lane_blind = HashMap::new();
            for (name, b) in raw.blind.get(*lane).into_iter().flatten() {
                if let Some(cid) = resolve(champs, name, &mut skipped) {
                    lane_blind.insert(
                        cid,
                        ProBlindStats {
                            games: b.games,
                            n: b.n,
                            blind_games: b.blind_games,
                            blind_n: b.blind_n,
                            blind_wr: b.blind_wr,
                            first_round: b.first_round,
                        },
                    );
                }
            }
            responses.insert((*lane).to_string(), lane_resp);
            response_totals.insert((*lane).to_string(), lane_totals);
            blind.insert((*lane).to_string(), lane_blind);
        }
        skipped.sort();
        Ok(ProData {
            games: raw.games,
            first_game: raw.first_game,
            last_game: raw.last_game,
            rows,
            champs: champs_out,
            skipped,
            responses,
            response_totals,
            blind,
        })
    }

    /// The header's pro window, e.g. `55 pro games 2026`.
    pub fn label(&self) -> String {
        let year = |d: &str| d.chars().take(4).collect::<String>();
        let (first, last) = (year(&self.first_game), year(&self.last_game));
        let years = if first == last {
            last
        } else {
            format!("{first}–{}", last.chars().skip(2).collect::<String>())
        };
        format!("{} pro games {years}", self.games)
    }

    pub fn champ(&self, role: &str, cid: i32) -> Option<&ChampStats> {
        self.champs.get(role).and_then(|m| m.get(&cid))
    }
}

/// Data Dragon id of the champion `name` as the aggregate spells it; `None` notes it in `skipped`.
fn resolve(champs: &Champions, name: &str, skipped: &mut Vec<String>) -> Option<i32> {
    let id = champs.id_from_slug(name);
    if id.is_none() && !skipped.iter().any(|s| s == name) {
        skipped.push(name.to_string());
    }
    id
}

/// Pair tables by role and Data Dragon id; pairs whose lane or champion is unknown are left out.
fn pairs(
    champs: &Champions,
    raw: &HashMap<String, HashMap<String, RawPair>>,
    skipped: &mut Vec<String>,
) -> HashMap<String, HashMap<i32, Pair>> {
    let mut out = HashMap::new();
    for (lane, by_name) in raw {
        if !LANES.contains(&lane.as_str()) {
            continue;
        }
        let mut inner = HashMap::new();
        for (name, RawPair(wr, games, delta)) in by_name {
            if let Some(cid) = resolve(champs, name, skipped) {
                inner.insert(cid, Pair::with_delta(*wr, *games, *delta));
            }
        }
        if !inner.is_empty() {
            out.insert(lane.clone(), inner);
        }
    }
    out
}

/// `master + w * (pro - master)` with `w = share * g / (g + k)`, `g` being the (recency-weighted)
/// pro games behind `pro`: a thin pro sample barely moves the value and a deep one approaches
/// `share` of the gap. Under `min_games` the pro value is ignored outright: a win rate from a
/// handful of games is mostly noise (one game is 0 or 100%).
fn shrunk(master: f64, pro: f64, g: u32, by: Blend) -> f64 {
    let g = g as f64;
    if g < by.min_games {
        return master;
    }
    master + by.share * g / (g + by.k) * (pro - master)
}

/// The blend's constants: the largest share of the Master+/pro gap pro data can close, the
/// shrinkage constant `k` (pro games at which half of that share is reached) and the fewest pro
/// games a value needs to move at all.
#[derive(Debug, Clone, Copy)]
pub struct Blend {
    pub share: f64,
    pub k: f64,
    pub min_games: f64,
}

/// `master` statistics pulled toward `pro` by the shrunk fixed share: the win rate, the average
/// win rate and every pair Master+ also has each move by their own pro games' weight. Game counts
/// stay Master+'s, and pairs only the pros have are not added.
pub fn blend(master: &ChampStats, pro: &ChampStats, by: Blend) -> ChampStats {
    let mut out = master.clone();
    out.wr = shrunk(master.wr, pro.wr, pro.games, by);
    out.avg_wr = Some(shrunk(master.avg_wr.unwrap_or(AVG_WR), AVG_WR, pro.games, by));
    for (mine, theirs) in [
        (&mut out.matchups, &pro.matchups),
        (&mut out.synergies, &pro.synergies),
    ] {
        for (lane, by_id) in mine.iter_mut() {
            let Some(pro_lane) = theirs.get(lane) else {
                continue;
            };
            for (cid, pair) in by_id.iter_mut() {
                if let Some(p) = pro_lane.get(cid) {
                    let md = pair.delta.unwrap_or_else(|| pair.wr - master.wr);
                    let pd = p.delta.unwrap_or_else(|| p.wr - pro.wr);
                    pair.wr = shrunk(pair.wr, p.wr, p.games, by);
                    pair.delta = Some(shrunk(md, pd, p.games, by));
                }
            }
        }
    }
    out
}

/// Master+ tier-list rows with pick rate and win-rate delta pulled toward the pro row of the same
/// champion the way `blend` does. Champions only the pros picked stay out: the Master+ list
/// defines the field.
pub fn blend_rows(
    master: HashMap<i32, TierRow>,
    pro: Option<&HashMap<i32, TierRow>>,
    by: Blend,
) -> HashMap<i32, TierRow> {
    let Some(pro) = pro else { return master };
    master
        .into_iter()
        .map(|(cid, mut r)| {
            if let Some(p) = pro.get(&cid) {
                r.pr = shrunk(r.pr, p.pr, p.games, by);
                r.avg_wr_delta = shrunk(r.avg_wr_delta, p.avg_wr_delta, p.games, by);
            }
            (cid, r)
        })
        .collect()
}

#[derive(Deserialize)]
struct Raw {
    schema: u32,
    first_game: String,
    last_game: String,
    games: u32,
    rows: HashMap<String, HashMap<String, RawRow>>,
    champs: HashMap<String, HashMap<String, RawChamp>>,
    #[serde(default)]
    responses: HashMap<String, HashMap<String, HashMap<String, RawResponse>>>,
    #[serde(default)]
    response_totals: HashMap<String, HashMap<String, RawTotal>>,
    #[serde(default)]
    blind: HashMap<String, HashMap<String, RawBlind>>,
}

/// `[win rate, weighted games, raw games]` of one response.
#[derive(Deserialize)]
struct RawResponse(f64, f64, u32);

/// `[weighted games, raw games]` a champion was answered.
#[derive(Deserialize)]
struct RawTotal(f64, u32);

#[derive(Deserialize)]
struct RawBlind {
    games: f64,
    n: u32,
    blind_games: f64,
    blind_n: u32,
    blind_wr: Option<f64>,
    first_round: f64,
}

#[derive(Deserialize)]
struct RawRow {
    pr: f64,
    games: u32,
    avg_wr_delta: f64,
}

#[derive(Deserialize)]
struct RawChamp {
    wr: f64,
    games: u32,
    matchups: HashMap<String, HashMap<String, RawPair>>,
    synergies: HashMap<String, HashMap<String, RawPair>>,
}

/// `[win rate, games, delta]` of one matchup or synergy.
#[derive(Deserialize)]
struct RawPair(f64, u32, f64);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn champs() -> Champions {
        Champions::from_json(
            &json!({"data": {
                "Gnar": {"key": "150", "id": "Gnar", "name": "Gnar", "image": {"full": "Gnar.png"}, "info": {"attack": 5, "magic": 6}, "tags": ["Fighter"]},
                "Renekton": {"key": "58", "id": "Renekton", "name": "Renekton", "image": {"full": "Renekton.png"}, "info": {"attack": 5, "magic": 6}, "tags": ["Fighter"]}
            }}),
            "1.0",
        )
    }

    fn stats(wr: f64, games: u32) -> ChampStats {
        ChampStats {
            champion_id: 10,
            lane: "top".into(),
            wr,
            games,
            avg_wr: Some(50.0),
            matchups: HashMap::new(),
            synergies: HashMap::new(),
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    const BY: Blend = Blend { share: 0.25, k: 50.0, min_games: 0.0 };

    #[test]
    fn shrunk_ignores_pro_values_below_min_games() {
        let by = Blend { share: 0.25, k: 200.0, min_games: 10.0 };
        // One pro win must not move a 50% champion at all.
        assert!(close(shrunk(50.0, 100.0, 1, by), 50.0));
        assert!(close(shrunk(50.0, 100.0, 9, by), 50.0));
        // 50 games: 0.25 * 50 / 250 = 5% of the gap.
        assert!(close(shrunk(50.0, 60.0, 50, by), 50.5));
    }

    #[test]
    fn blend_pulls_each_value_by_its_own_pro_games() {
        let mut master = stats(52.0, 1000);
        master.matchups.insert(
            "top".into(),
            HashMap::from([
                (20, Pair::with_delta(55.0, 200, 2.0)),
                (21, Pair::with_delta(53.0, 50, 0.5)),
            ]),
        );
        master.synergies.insert(
            "jungle".into(),
            HashMap::from([(30, Pair::with_delta(51.0, 100, -1.0))]),
        );
        let mut pro = stats(60.0, 50);
        pro.matchups.insert(
            "top".into(),
            HashMap::from([(20, Pair::with_delta(70.0, 150, 8.0))]),
        );
        pro.synergies.insert(
            "jungle".into(),
            HashMap::from([(31, Pair::with_delta(100.0, 1, 5.0))]),
        );

        let all = blend(&master, &pro, BY);
        assert_eq!(
            (all.champion_id, all.lane.as_str(), all.games),
            (10, "top", 1000)
        );
        // w = 0.25 * 50 / 100 = 0.125
        assert!(close(all.wr, 52.0 + 0.125 * 8.0), "{}", all.wr);
        assert!(close(all.avg_wr.unwrap(), 50.0));
        let m = &all.matchups["top"];
        // w = 0.25 * 150 / 200 = 0.1875
        assert_eq!(m[&20].games, 200);
        assert!(close(m[&20].wr, 55.0 + 0.1875 * 15.0), "{}", m[&20].wr);
        assert!(close(m[&20].delta.unwrap(), 2.0 + 0.1875 * 6.0));
        assert_eq!(
            (m[&21].games, m[&21].wr, m[&21].delta),
            (50, 53.0, Some(0.5))
        );
        let s = &all.synergies["jungle"];
        assert_eq!(
            (s[&30].games, s[&30].wr, s[&30].delta),
            (100, 51.0, Some(-1.0))
        );
        assert!(s.get(&31).is_none(), "pairs Master+ lacks are not added");

        let none = blend(&master, &pro, Blend { share: 0.0, ..BY });
        assert_eq!((none.wr, none.games), (master.wr, master.games));
        let m = &none.matchups["top"][&20];
        assert_eq!((m.wr, m.games, m.delta), (55.0, 200, Some(2.0)));
    }

    #[test]
    fn small_pro_sample_barely_moves_and_large_one_nears_the_share() {
        let master = stats(50.0, 1000);
        let small = blend(&master, &stats(70.0, 1), BY).wr;
        let large = blend(&master, &stats(70.0, 1_000_000), BY).wr;
        // gap is 20: one game moves 20 * 0.25 / 51, a million games nearly 20 * 0.25
        assert!(close(small, 50.0 + 20.0 * 0.25 / 51.0), "{small}");
        assert!(small - 50.0 < 0.15);
        assert!((large - 50.0 - 5.0).abs() < 0.01, "{large}");
    }

    #[test]
    fn blend_rows_shrinks_pick_rates_toward_pro() {
        let master = HashMap::from([(
            103,
            TierRow {
                pr: 10.0,
                games: 1000,
                avg_wr_delta: 2.0,
            },
        )]);
        let pro = HashMap::from([
            (
                103,
                TierRow {
                    pr: 20.0,
                    games: 50,
                    avg_wr_delta: 8.0,
                },
            ),
            (
                55,
                TierRow {
                    pr: 30.0,
                    games: 3,
                    avg_wr_delta: 1.0,
                },
            ),
        ]);
        let out = blend_rows(master.clone(), Some(&pro), BY);
        assert_eq!(out.len(), 1, "pro-only champions stay out");
        let r = &out[&103];
        // w = 0.125
        assert_eq!(r.games, 1000);
        assert!(
            close(r.pr, 10.0 + 0.125 * 10.0) && close(r.avg_wr_delta, 2.0 + 0.125 * 6.0),
            "{} {}",
            r.pr,
            r.avg_wr_delta
        );

        let same = blend_rows(master, None, BY);
        let r = &same[&103];
        assert_eq!((r.pr, r.games, r.avg_wr_delta), (10.0, 1000, 2.0));
    }

    fn doc_with_pro_tables() -> Value {
        json!({
            "schema": 1, "first_game": "2026-07-26", "last_game": "2026-10-13", "games": 55,
            "rows": {}, "champs": {},
            "responses": {"top": {"Gnar": {"Renekton": [60.0, 3.0, 5], "Not A Champion": [50.0, 1.0, 1]}}},
            "response_totals": {"top": {"Gnar": [4.0, 6]}},
            "blind": {"top": {"Gnar": {"games": 20.0, "n": 25, "blind_games": 10.0, "blind_n": 12,
                                       "blind_wr": 60.0, "first_round": 0.34},
                              "Renekton": {"games": 5.0, "n": 6, "blind_games": 0.0, "blind_n": 0,
                                           "blind_wr": null, "first_round": 0.0}}}
        })
    }

    #[test]
    fn new_tables_are_optional_and_parsed_when_present() {
        let mut doc = doc_with_pro_tables();
        let pro = ProData::from_json(&doc, &champs()).unwrap();
        assert_eq!(pro.skipped, ["Not A Champion"]);
        assert_eq!(pro.responses["top"][&150].len(), 1);
        assert_eq!(pro.response_totals["top"][&150], (4.0, 6));
        assert_eq!(pro.blind["top"][&150].blind_n, 12);
        assert_eq!(pro.blind["top"][&58].blind_wr, None);

        for k in ["responses", "response_totals", "blind"] {
            doc.as_object_mut().unwrap().remove(k);
        }
        let old = ProData::from_json(&doc, &champs()).unwrap();
        assert!(old.responses["top"].is_empty() && old.blind["top"].is_empty());
        assert!(old.answers("top", 150).is_empty());
        assert!(old.blind_signal("top", 150, 10.0, 0.25).is_none());
    }

    #[test]
    fn answers_carry_their_share_of_the_total_and_a_shrunk_win_rate() {
        let pro = ProData::from_json(&doc_with_pro_tables(), &champs()).unwrap();
        let a = pro.answers("top", 150);
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].champion_id, a[0].n), (58, 5));
        assert!(close(a[0].share, 0.75), "{}", a[0].share);
        // 50 + 10 * 5 / 15
        assert!(close(a[0].shrunk_wr(), 53.3333), "{}", a[0].shrunk_wr());
        assert!(a[0].is_notable());
        let thin = ProAnswer { n: 2, ..a[0].clone() };
        assert!(!thin.is_notable());
        let rare = ProAnswer { share: 0.05, ..a[0].clone() };
        assert!(!rare.is_notable());
        assert!(pro.answers("top", 58).is_empty());
    }

    #[test]
    fn blind_signal_shrinks_the_blind_win_rate_toward_even() {
        let pro = ProData::from_json(&doc_with_pro_tables(), &champs()).unwrap();
        let s = pro.blind_signal("top", 150, 10.0, 0.25).unwrap();
        // (60 - 50) * 10 / 20
        assert!(close(s.delta, 5.0) && close(s.value, 1.25), "{} {}", s.delta, s.value);
        assert!(close(s.first_round, 0.34) && s.n == 12);
        let deeper = pro.blind_signal("top", 150, 1.0, 0.25).unwrap();
        assert!(deeper.delta > s.delta && deeper.delta < 10.0);
        assert!(pro.blind_signal("top", 58, 10.0, 0.25).is_none(), "no blind games");
        assert!(pro.blind_signal("top", 999, 10.0, 0.25).is_none());
        assert!(pro.blind_signal("jungle", 150, 10.0, 0.25).is_none());
    }

    #[test]
    fn from_json_maps_names_and_rejects_bad_files() {
        let mut doc = json!({
            "schema": 1, "generated_at": "2026-11-28T12:00:00Z", "first_game": "2026-07-26", "last_game": "2026-10-13",
            "games": 55, "series": 18,
            "rows": {"top": {"Gnar": {"pr": 18.2, "games": 10, "avg_wr_delta": 3.0},
                             "Not A Champion": {"pr": 1.8, "games": 1, "avg_wr_delta": 0.0}}},
            "champs": {"top": {"Gnar": {"wr": 53.0, "games": 10,
                                        "matchups": {"top": {"Renekton": [50.0, 2, -3.5]}},
                                        "synergies": {"jungle": {"Vi": [60.0, 1, 1.0]}}}},
                       "middle": {"Not A Champion": {"wr": 100.0, "games": 1, "matchups": {}, "synergies": {}}}}
        });
        let pro = ProData::from_json(&doc, &champs()).unwrap();
        assert_eq!(
            (pro.games, pro.label()),
            (55, "55 pro games 2026".to_string())
        );
        assert_eq!(pro.skipped, ["Not A Champion", "Vi"]);
        let gnar = &pro.champs["top"][&150];
        assert_eq!(
            (
                gnar.champion_id,
                gnar.lane.as_str(),
                gnar.wr,
                gnar.games,
                gnar.avg_wr
            ),
            (150, "top", 53.0, 10, Some(50.0))
        );
        let mu = &gnar.matchups["top"][&58];
        assert_eq!((mu.wr, mu.games, mu.delta), (50.0, 2, Some(-3.5)));
        assert!(
            gnar.synergies.is_empty(),
            "a pair with an unknown champion is left out"
        );
        assert_eq!(pro.champs["top"].len(), 1);
        let row = &pro.rows["top"][&150];
        assert_eq!((row.pr, row.games, row.avg_wr_delta), (18.2, 10, 3.0));
        assert_eq!(pro.rows["top"].len(), 1);

        doc["first_game"] = json!("2025-07-26");
        assert_eq!(
            ProData::from_json(&doc, &champs()).unwrap().label(),
            "55 pro games 2025–26"
        );

        for (pointer, value, expected) in [
            ("/schema", json!(2), "schema"),
            ("/games", json!(0), "no games"),
            ("/first_game", json!("202"), "bad dates"),
        ] {
            let mut bad = doc.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            let err = ProData::from_json(&bad, &champs()).unwrap_err();
            assert!(err.contains(expected), "{pointer}: {err}");
        }
        assert!(
            ProData::from_json(&json!({"schema": 1}), &champs())
                .unwrap_err()
                .contains("malformed")
        );
    }
}
