//! Pro-player games for a champion and role, from op.gg's public esports "probuilds" endpoint:
//! the parsed rows, role mapping, the summary over loaded games and the lane-opponent filter.

use serde::Deserialize;
use std::collections::HashMap;

/// Regions the endpoint was seen to answer for (`all` is rejected). Korea has by far the most games.
pub const REGIONS: &[&str] = &["kr", "euw", "na"];
pub const DEFAULT_REGION: &str = "kr";

/// The endpoint's position name for one of the app's lane names (`LANES`).
pub fn opgg_position(lane: &str) -> Option<&'static str> {
    match lane {
        "top" => Some("TOP"),
        "jungle" => Some("JUNGLE"),
        "middle" => Some("MID"),
        "bottom" => Some("ADC"),
        "support" => Some("SUPPORT"),
        _ => None,
    }
}

pub fn region_or_default(region: &str) -> &'static str {
    let r = region.trim().to_ascii_lowercase();
    REGIONS.iter().copied().find(|x| *x == r).unwrap_or(DEFAULT_REGION)
}

/// The champion page for a champion key (`Camille`, `MissFortune`) on op.gg's esports site.
pub fn champion_page_url(key: &str) -> String {
    format!("https://esports.op.gg/probuilds/champions/{}", key.to_ascii_lowercase())
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProOpponent {
    pub champion_id: i32,
    pub kills: i32,
    pub deaths: i32,
    pub assists: i32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProGame {
    pub key: String,
    pub game_id: String,
    pub region: String,
    pub participant_id: i32,
    pub created_ms: i64,
    pub patch: String,
    pub length_secs: u32,
    pub win: bool,
    pub nickname: String,
    pub team: String,
    pub champion_id: i32,
    pub position: String,
    pub spells: Vec<i32>,
    pub keystone: i32,
    pub primary_page: i32,
    pub secondary_page: i32,
    /// Non-empty item slots only.
    pub items: Vec<i32>,
    pub trinket: i32,
    pub kills: i32,
    pub deaths: i32,
    pub assists: i32,
    pub cs: i32,
    pub cs_per_min: f64,
    pub kill_participation: i32,
    pub op_score: Option<f64>,
    pub op_rank: Option<i32>,
    pub opponent: Option<ProOpponent>,
}

impl ProGame {
    pub fn kda_text(&self) -> String {
        format!("{}/{}/{}", self.kills, self.deaths, self.assists)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MetaName {
    pub name: String,
    pub icon: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MetaChamp {
    pub key: String,
    pub name: String,
    pub icon: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MetaItem {
    pub name: String,
    pub icon: String,
    pub depth: i32,
    pub from_items: Vec<i32>,
    pub into_items: Vec<i32>,
}

impl MetaItem {
    /// Boots upgraded from the basic Boots.
    pub fn is_boots(&self) -> bool {
        self.from_items.contains(&1001)
    }

    /// A finished item: a legendary that builds into nothing (boots are tracked separately).
    pub fn is_core(&self) -> bool {
        self.depth >= 3 && self.into_items.is_empty() && !self.is_boots()
    }
}

/// Names and icons for the ids in the rows, merged over every loaded page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProMeta {
    pub champions: HashMap<i32, MetaChamp>,
    pub items: HashMap<i32, MetaItem>,
    pub spells: HashMap<i32, MetaName>,
    pub runes: HashMap<i32, MetaName>,
    pub rune_pages: HashMap<i32, MetaName>,
}

impl ProMeta {
    pub fn merge(&mut self, other: ProMeta) {
        self.champions.extend(other.champions);
        self.items.extend(other.items);
        self.spells.extend(other.spells);
        self.runes.extend(other.runes);
        self.rune_pages.extend(other.rune_pages);
    }

    pub fn champ_name(&self, id: i32) -> String {
        self.champions.get(&id).map_or_else(|| format!("#{id}"), |c| c.name.clone())
    }

    pub fn item_name(&self, id: i32) -> String {
        self.items.get(&id).map_or_else(|| format!("Item {id}"), |i| i.name.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProPage {
    pub rows: Vec<ProGame>,
    pub meta: ProMeta,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

// ---- wire format ----

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPage {
    status: String,
    rows: Vec<RawRow>,
    meta: RawMeta,
    #[serde(rename = "nextCursor")]
    next_cursor: Option<String>,
    #[serde(rename = "hasMore")]
    has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawTeam {
    name: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPro {
    nickname: Option<String>,
    team: Option<RawTeam>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawOpScore {
    score: Option<f64>,
    rank: Option<i32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawOpponent {
    #[serde(rename = "championId")]
    champion_id: i32,
    kills: i32,
    deaths: i32,
    assists: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawRow {
    key: String,
    #[serde(rename = "gameId")]
    game_id: String,
    region: String,
    #[serde(rename = "participantId")]
    participant_id: i32,
    #[serde(rename = "createdAtMs")]
    created_ms: i64,
    #[serde(rename = "metaVersion")]
    patch: String,
    #[serde(rename = "gameLengthSecond")]
    length_secs: u32,
    result: String,
    pro: RawPro,
    #[serde(rename = "championId")]
    champion_id: i32,
    position: String,
    spells: Vec<i32>,
    #[serde(rename = "keystoneId")]
    keystone: i32,
    #[serde(rename = "primaryPageId")]
    primary_page: i32,
    #[serde(rename = "secondaryPageId")]
    secondary_page: i32,
    items: Vec<Option<i32>>,
    #[serde(rename = "trinketId")]
    trinket: Option<i32>,
    kills: i32,
    deaths: i32,
    assists: i32,
    cs: i32,
    #[serde(rename = "csPerMinute")]
    cs_per_min: f64,
    #[serde(rename = "killParticipation")]
    kill_participation: i32,
    #[serde(rename = "opScore")]
    op_score: Option<RawOpScore>,
    opponent: Option<RawOpponent>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawNamed {
    name: String,
    #[serde(rename = "imageUrl")]
    image_url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawChamp {
    key: String,
    name: String,
    #[serde(rename = "imageUrl")]
    image_url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawItem {
    name: String,
    #[serde(rename = "imageUrl")]
    image_url: String,
    depth: i32,
    #[serde(rename = "fromItems")]
    from_items: Vec<i32>,
    #[serde(rename = "intoItems")]
    into_items: Vec<i32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawMeta {
    champions: HashMap<String, RawChamp>,
    items: HashMap<String, RawItem>,
    spells: HashMap<String, RawNamed>,
    runes: HashMap<String, RawNamed>,
    #[serde(rename = "runePages")]
    rune_pages: HashMap<String, RawNamed>,
}

fn by_id<T, U>(map: HashMap<String, T>, f: impl Fn(T) -> U) -> HashMap<i32, U> {
    map.into_iter().filter_map(|(k, v)| k.parse().ok().map(|id| (id, f(v)))).collect()
}

fn named(n: RawNamed) -> MetaName {
    MetaName { name: n.name, icon: n.image_url }
}

/// Parse one page of the games endpoint. Errors only when the body is not the expected JSON or the
/// endpoint says the request was invalid; unknown or missing fields are tolerated.
pub fn parse_page(body: &str) -> Result<ProPage, String> {
    let raw: RawPage = serde_json::from_str(body).map_err(|e| format!("unexpected response: {e}"))?;
    if raw.status != "ok" {
        return Err(format!("endpoint status {:?}", raw.status));
    }
    let rows = raw
        .rows
        .into_iter()
        .map(|r| {
            let opponent = r.opponent.filter(|o| o.champion_id != 0).map(|o| ProOpponent {
                champion_id: o.champion_id,
                kills: o.kills,
                deaths: o.deaths,
                assists: o.assists,
            });
            ProGame {
                key: r.key,
                game_id: r.game_id,
                region: r.region,
                participant_id: r.participant_id,
                created_ms: r.created_ms,
                patch: r.patch,
                length_secs: r.length_secs,
                win: r.result.eq_ignore_ascii_case("WIN"),
                nickname: r.pro.nickname.unwrap_or_default(),
                team: r.pro.team.and_then(|t| t.name).unwrap_or_default(),
                champion_id: r.champion_id,
                position: r.position,
                spells: r.spells,
                keystone: r.keystone,
                primary_page: r.primary_page,
                secondary_page: r.secondary_page,
                items: r.items.into_iter().flatten().filter(|&i| i != 0).collect(),
                trinket: r.trinket.unwrap_or(0),
                kills: r.kills,
                deaths: r.deaths,
                assists: r.assists,
                cs: r.cs,
                cs_per_min: r.cs_per_min,
                kill_participation: r.kill_participation,
                op_score: r.op_score.as_ref().and_then(|s| s.score),
                op_rank: r.op_score.as_ref().and_then(|s| s.rank),
                opponent,
            }
        })
        .collect();
    let m = raw.meta;
    let meta = ProMeta {
        champions: by_id(m.champions, |c| MetaChamp { key: c.key, name: c.name, icon: c.image_url }),
        items: by_id(m.items, |i| MetaItem {
            name: i.name,
            icon: i.image_url,
            depth: i.depth,
            from_items: i.from_items,
            into_items: i.into_items,
        }),
        spells: by_id(m.spells, named),
        runes: by_id(m.runes, named),
        rune_pages: by_id(m.rune_pages, named),
    };
    let next_cursor = raw.next_cursor.filter(|c| !c.is_empty());
    Ok(ProPage { has_more: raw.has_more && next_cursor.is_some(), rows, meta, next_cursor })
}

// ---- summary ----

/// How often something appears among the loaded games and how those games went.
#[derive(Debug, Clone, PartialEq)]
pub struct Stat<K> {
    pub key: K,
    pub games: u32,
    pub wins: u32,
}

impl<K> Stat<K> {
    /// Percentage of `sample` games.
    pub fn share(&self, sample: u32) -> f64 {
        if sample == 0 { 0.0 } else { self.games as f64 * 100.0 / sample as f64 }
    }

    pub fn win_rate(&self) -> f64 {
        if self.games == 0 { 0.0 } else { self.wins as f64 * 100.0 / self.games as f64 }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProSummary {
    pub sample: u32,
    pub wins: u32,
    pub keystones: Vec<Stat<i32>>,
    /// Spell pairs, ordered low id first so Flash+Ignite and Ignite+Flash count together.
    pub spells: Vec<Stat<(i32, i32)>>,
    pub core_items: Vec<Stat<i32>>,
    pub boots: Vec<Stat<i32>>,
}

fn tally<K: std::hash::Hash + Eq + Clone + Ord>(
    games: &[&ProGame],
    keys: impl Fn(&ProGame) -> Vec<K>,
    limit: usize,
) -> Vec<Stat<K>> {
    let mut map: HashMap<K, (u32, u32)> = HashMap::new();
    for g in games {
        let mut ks = keys(g);
        ks.sort();
        ks.dedup();
        for k in ks {
            let e = map.entry(k).or_default();
            e.0 += 1;
            e.1 += g.win as u32;
        }
    }
    let mut out: Vec<Stat<K>> = map.into_iter().map(|(key, (games, wins))| Stat { key, games, wins }).collect();
    out.sort_by(|a, b| b.games.cmp(&a.games).then(b.wins.cmp(&a.wins)).then(a.key.cmp(&b.key)));
    out.truncate(limit);
    out
}

pub const SUMMARY_ITEMS: usize = 6;

pub fn summarize(games: &[&ProGame], meta: &ProMeta) -> ProSummary {
    let core = |id: &i32| meta.items.get(id).is_some_and(|i| i.is_core());
    let boots = |id: &i32| meta.items.get(id).is_some_and(|i| i.is_boots());
    ProSummary {
        sample: games.len() as u32,
        wins: games.iter().filter(|g| g.win).count() as u32,
        keystones: tally(games, |g| if g.keystone != 0 { vec![g.keystone] } else { vec![] }, 3),
        spells: tally(
            games,
            |g| match g.spells[..] {
                [a, b] => vec![(a.min(b), a.max(b))],
                _ => vec![],
            },
            2,
        ),
        core_items: tally(games, |g| g.items.iter().copied().filter(core).collect(), SUMMARY_ITEMS),
        boots: tally(games, |g| g.items.iter().copied().filter(boots).collect(), 1),
    }
}

/// Games played against `opponent_champion` in the lane.
pub fn filter_vs(rows: &[ProGame], opponent_champion: i32) -> Vec<&ProGame> {
    rows.iter()
        .filter(|g| g.opponent.as_ref().is_some_and(|o| o.champion_id == opponent_champion))
        .collect()
}

// ---- one game's build (purchase order) ----

/// The game's page on op.gg esports; it carries the player's puuid that the build endpoint needs.
pub fn match_page_url(g: &ProGame) -> String {
    format!(
        "https://esports.op.gg/probuilds/matches/{}/{}/{}/{}",
        g.region,
        urlencoding::encode(&g.game_id),
        g.created_ms,
        g.participant_id
    )
}

/// The player's puuid from a match page: `props.pageProps.match.header.row.puuid` of its
/// `__NEXT_DATA__` JSON.
pub fn puuid_from_match_page(html: &str) -> Option<String> {
    let start = html.find("id=\"__NEXT_DATA__\"")?;
    let body = &html[start..];
    let open = body.find('>')? + 1;
    let close = body[open..].find("</script>")? + open;
    let v: serde_json::Value = serde_json::from_str(&body[open..close]).ok()?;
    v.pointer("/props/pageProps/match/header/row/puuid")?
        .as_str()
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemAction {
    Bought,
    Sold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemEvent {
    pub action: ItemAction,
    pub ms: u64,
    pub item: i32,
}

/// One stop on the build path: what was bought or sold in one minute of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildStep {
    pub minute: u32,
    /// In purchase order; the same item bought (or sold) back to back is one entry with a count.
    pub items: Vec<(ItemAction, i32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProBuild {
    /// Purchases and sales in time order, undos already applied.
    pub events: Vec<ItemEvent>,
    /// Skill slot (1-4 = Q W E R) of each level-up, in order.
    pub skills: Vec<u8>,
    /// Names and icons for the items in `events`.
    pub items: HashMap<i32, MetaItem>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawItemEvent {
    #[serde(rename = "type")]
    kind: String,
    timestamp: u64,
    #[serde(rename = "itemId")]
    item_id: i32,
    #[serde(rename = "beforeId")]
    before_id: Option<i32>,
    #[serde(rename = "afterId")]
    after_id: Option<i32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSkillEvent {
    timestamp: u64,
    #[serde(rename = "skillSlot")]
    skill_slot: u8,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawBuild {
    #[serde(rename = "itemEvents")]
    item_events: Vec<RawItemEvent>,
    #[serde(rename = "skillEvents")]
    skill_events: Vec<RawSkillEvent>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawBuildMeta {
    items: HashMap<String, RawItem>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawBuildPage {
    status: String,
    build: Option<RawBuild>,
    meta: RawBuildMeta,
}

/// Purchases and sales in time order with each undo removing the latest purchase (or sale) it
/// takes back, as op.gg does.
fn resolve_undos(mut raw: Vec<RawItemEvent>) -> Vec<ItemEvent> {
    raw.sort_by_key(|e| e.timestamp);
    let mut out: Vec<ItemEvent> = Vec::new();
    for e in raw {
        let action = match e.kind.as_str() {
            "ITEM_PURCHASED" => ItemAction::Bought,
            "ITEM_SOLD" => ItemAction::Sold,
            "ITEM_UNDO" => {
                // An undone sale has no before item and the sold item as after.
                let (undone, item) = match (e.before_id, e.after_id) {
                    (None, Some(after)) => (ItemAction::Sold, after),
                    (before, _) => (ItemAction::Bought, before.unwrap_or(e.item_id)),
                };
                if let Some(i) = out.iter().rposition(|x| x.action == undone && x.item == item) {
                    out.remove(i);
                }
                continue;
            }
            _ => continue,
        };
        out.push(ItemEvent { action, ms: e.timestamp, item: e.item_id });
    }
    out
}

/// Parse the build endpoint. `Ok(None)` when op.gg has no build for the game.
pub fn parse_build(body: &str) -> Result<Option<ProBuild>, String> {
    let raw: RawBuildPage = serde_json::from_str(body).map_err(|e| format!("unexpected response: {e}"))?;
    if raw.status != "ok" {
        return Err(format!("endpoint status {:?}", raw.status));
    }
    let Some(b) = raw.build else { return Ok(None) };
    let mut skills = b.skill_events;
    skills.sort_by_key(|e| e.timestamp);
    Ok(Some(ProBuild {
        events: resolve_undos(b.item_events),
        skills: skills.into_iter().map(|e| e.skill_slot).filter(|s| (1..=4).contains(s)).collect(),
        items: by_id(raw.meta.items, |i| MetaItem {
            name: i.name,
            icon: i.image_url,
            depth: i.depth,
            from_items: i.from_items,
            into_items: i.into_items,
        }),
    }))
}

/// The events grouped by game minute, like op.gg's item build.
pub fn build_steps(events: &[ItemEvent]) -> Vec<BuildStep> {
    let mut steps: Vec<BuildStep> = Vec::new();
    for e in events {
        let minute = (e.ms / 60_000) as u32;
        if steps.last().is_none_or(|s| s.minute != minute) {
            steps.push(BuildStep { minute, items: Vec::new() });
        }
        let items = &mut steps.last_mut().unwrap().items;
        match items.last_mut() {
            Some((a, id, n)) if *a == e.action && *id == e.item => *n += 1,
            _ => items.push((e.action, e.item, 1)),
        }
    }
    steps
}

pub fn time_ago(created_ms: i64, now_ms: i64) -> String {
    let secs = ((now_ms - created_ms) / 1000).max(0);
    match secs {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86399 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86400),
    }
}

pub fn clock(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> ProPage {
        let body = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/probuilds_page.json"),
        )
        .unwrap();
        parse_page(&body).unwrap()
    }

    fn game(win: bool, keystone: i32, spells: &[i32], items: &[i32], opp: Option<i32>) -> ProGame {
        ProGame {
            win,
            keystone,
            spells: spells.to_vec(),
            items: items.to_vec(),
            opponent: opp.map(|c| ProOpponent { champion_id: c, ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn parses_build_and_applies_undos() {
        let body = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/probuilds_build.json"),
        )
        .unwrap();
        let b = parse_build(&body).unwrap().unwrap();
        // 1018 and 1029 were bought, undone, then 1018 bought again: 1029 never shows.
        let at_7: Vec<i32> = b.events.iter().filter(|e| e.ms / 60_000 == 7).map(|e| e.item).collect();
        assert_eq!(at_7, vec![1018, 1036, 2055]);
        assert!(b.events.iter().any(|e| e.action == ItemAction::Sold && e.item == 2031));
        assert!(b.events.windows(2).all(|w| w[0].ms <= w[1].ms));
        assert!(!b.skills.is_empty());
        assert!(b.items.contains_key(&1001));

        let steps = build_steps(&b.events);
        assert_eq!(steps[0].minute, 0);
        // Two health potions bought back to back collapse into one entry with a count.
        assert!(steps[0].items.contains(&(ItemAction::Bought, 2003, 2)));
        assert!(steps.windows(2).all(|w| w[0].minute < w[1].minute));
    }

    #[test]
    fn undo_of_a_sale_restores_it() {
        let ev = |kind: &str, t, item, before, after| RawItemEvent {
            kind: kind.into(),
            timestamp: t,
            item_id: item,
            before_id: before,
            after_id: after,
        };
        let out = resolve_undos(vec![
            ev("ITEM_PURCHASED", 1, 1055, None, None),
            ev("ITEM_SOLD", 2, 1055, None, None),
            ev("ITEM_UNDO", 3, 0, None, Some(1055)),
        ]);
        assert_eq!(out, vec![ItemEvent { action: ItemAction::Bought, ms: 1, item: 1055 }]);
    }

    #[test]
    fn no_build_is_none() {
        assert_eq!(parse_build(r#"{"status":"ok","build":null,"meta":{}}"#).unwrap(), None);
    }

    #[test]
    fn reads_puuid_from_match_page() {
        let html = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"match":{"header":{"row":{"puuid":"abc"}}}}}}</script></html>"#;
        assert_eq!(puuid_from_match_page(html).as_deref(), Some("abc"));
        assert_eq!(puuid_from_match_page("<html></html>"), None);
        let g = ProGame { region: "kr".into(), game_id: "a=".into(), created_ms: 5, participant_id: 8, ..Default::default() };
        assert_eq!(match_page_url(&g), "https://esports.op.gg/probuilds/matches/kr/a%3D/5/8");
    }

    #[test]
    fn parses_sample_response() {
        let p = page();
        assert_eq!(p.rows.len(), 5);
        assert!(p.has_more);
        assert!(p.next_cursor.is_some());
        let g = &p.rows[0];
        assert_eq!(g.nickname, "Jaehyuk");
        assert_eq!(g.team, "Dplus KIA Challengers");
        assert!(g.win);
        assert_eq!(g.patch, "16.24");
        assert_eq!(g.champion_id, 150);
        assert_eq!(g.items, vec![3078, 3071, 3082, 3047, 1055, 1028]);
        assert_eq!(g.kda_text(), "4/6/8");
        assert_eq!(g.length_secs, 1439);
        assert_eq!(g.opponent.as_ref().unwrap().champion_id, 799);
        assert_eq!(g.op_rank, Some(4));
        // a pro without a team still parses
        assert!(p.rows[3].team.is_empty());
        assert_eq!(p.meta.items[&3078].name, "Trinity Force");
        assert!(p.meta.items[&3078].is_core());
        assert!(p.meta.items[&3047].is_boots());
        assert_eq!(p.meta.runes[&8008].name, "Lethal Tempo");
        assert_eq!(p.meta.spells[&4].name, "Flash");
        assert!(!p.meta.champions[&799].name.is_empty());
    }

    #[test]
    fn rejects_invalid_status_and_garbage() {
        assert!(parse_page(r#"{"status":"invalid","rows":[],"nextCursor":null,"hasMore":false}"#).is_err());
        assert!(parse_page("<html>").is_err());
        let empty = parse_page(r#"{"status":"ok","rows":[],"nextCursor":"","hasMore":true}"#).unwrap();
        assert!(!empty.has_more);
    }

    #[test]
    fn maps_app_lanes_to_opgg_positions() {
        assert_eq!(opgg_position("top"), Some("TOP"));
        assert_eq!(opgg_position("jungle"), Some("JUNGLE"));
        assert_eq!(opgg_position("middle"), Some("MID"));
        assert_eq!(opgg_position("bottom"), Some("ADC"));
        assert_eq!(opgg_position("support"), Some("SUPPORT"));
        assert_eq!(opgg_position("nonsense"), None);
        for lane in crate::domain::scoring::LANES {
            assert!(opgg_position(lane).is_some(), "{lane}");
        }
    }

    #[test]
    fn region_falls_back_to_default() {
        assert_eq!(region_or_default("EUW"), "euw");
        assert_eq!(region_or_default("all"), "kr");
        assert_eq!(region_or_default(""), "kr");
    }

    #[test]
    fn summary_counts_share_and_win_rate() {
        let mut meta = ProMeta::default();
        meta.items.insert(
            3071,
            MetaItem { depth: 3, ..Default::default() },
        );
        meta.items.insert(3082, MetaItem { depth: 2, into_items: vec![3143], ..Default::default() });
        meta.items.insert(3047, MetaItem { depth: 2, from_items: vec![1001, 1029], ..Default::default() });
        meta.items.insert(1055, MetaItem::default());
        let games = [
            game(true, 8008, &[12, 4], &[3071, 3082, 3047, 1055], None),
            game(false, 8008, &[4, 12], &[3071, 3047], None),
            game(true, 8021, &[4, 14], &[3071], None),
            game(true, 8008, &[12, 4], &[3071, 9999], None),
        ];
        let refs: Vec<&ProGame> = games.iter().collect();
        let s = summarize(&refs, &meta);
        assert_eq!(s.sample, 4);
        assert_eq!(s.wins, 3);
        assert_eq!(s.keystones[0], Stat { key: 8008, games: 3, wins: 2 });
        assert_eq!(s.keystones[0].share(s.sample), 75.0);
        assert!((s.keystones[0].win_rate() - 66.666).abs() < 0.01);
        assert_eq!(s.spells[0], Stat { key: (4, 12), games: 3, wins: 2 });
        // only finished items: components, Doran's and unknown ids are dropped
        assert_eq!(s.core_items, vec![Stat { key: 3071, games: 4, wins: 3 }]);
        assert_eq!(s.boots, vec![Stat { key: 3047, games: 2, wins: 1 }]);
        assert_eq!(summarize(&[], &meta).sample, 0);
        assert_eq!(Stat { key: 1, games: 0, wins: 0 }.share(0), 0.0);
    }

    #[test]
    fn filters_games_by_lane_opponent() {
        let rows = vec![
            game(true, 1, &[], &[], Some(799)),
            game(false, 1, &[], &[], Some(80)),
            game(true, 1, &[], &[], None),
            game(true, 1, &[], &[], Some(799)),
        ];
        assert_eq!(filter_vs(&rows, 799).len(), 2);
        assert_eq!(filter_vs(&rows, 80).len(), 1);
        assert!(filter_vs(&rows, 1).is_empty());
        let p = page();
        assert_eq!(filter_vs(&p.rows, 799).len(), 1);
    }

    #[test]
    fn formats_time() {
        assert_eq!(time_ago(1_000_000, 1_000_000 + 30_000), "just now");
        assert_eq!(time_ago(0, 5 * 60_000), "5m ago");
        assert_eq!(time_ago(0, 3 * 3_600_000), "3h ago");
        assert_eq!(time_ago(0, 2 * 86_400_000), "2d ago");
        assert_eq!(time_ago(10_000, 0), "just now");
        assert_eq!(clock(1439), "23:59");
        assert_eq!(champion_page_url("MissFortune"), "https://esports.op.gg/probuilds/champions/missfortune");
    }
}
