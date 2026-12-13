//! Competitive (GRID) pro builds: one entry per player per game, with the purchase order, from the
//! `builds.json` that `scripts/pro_aggregate.py` writes next to the pro aggregate.

use serde::Deserialize;
use std::collections::HashMap;

use crate::domain::champions::{Champions, norm};
use crate::domain::ddragon::Assets;
use crate::domain::probuilds::{ItemAction, ItemEvent};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompGame {
    /// Unique per player and game.
    pub key: String,
    pub date: String,
    pub started_ms: i64,
    pub league: String,
    pub patch: String,
    pub length_secs: u32,
    pub player: String,
    pub team: String,
    pub champion_id: i32,
    pub role: String,
    pub win: bool,
    pub opponent_id: Option<i32>,
    pub kills: i32,
    pub deaths: i32,
    pub assists: i32,
    pub items: Vec<i32>,
    /// Purchases and sales in time order (undos applied by the script).
    pub events: Vec<ItemEvent>,
}

impl CompGame {
    pub fn kda_text(&self) -> String {
        format!("{}/{}/{}", self.kills, self.deaths, self.assists)
    }
}

#[derive(Debug, Clone, Default)]
pub struct CompBuilds {
    /// Newest first.
    pub games: Vec<CompGame>,
    /// Item names Data Dragon does not know (their events are left out).
    pub skipped_items: Vec<String>,
}

impl CompBuilds {
    /// Games on `cid` in `role`, newest first.
    pub fn for_champ(&self, cid: i32, role: &str) -> Vec<&CompGame> {
        self.games.iter().filter(|g| g.champion_id == cid && g.role == role).collect()
    }

    /// Games per champion in `role`.
    pub fn counts(&self, role: &str) -> HashMap<i32, u32> {
        let mut out = HashMap::new();
        for g in self.games.iter().filter(|g| g.role == role) {
            *out.entry(g.champion_id).or_insert(0) += 1;
        }
        out
    }
}

/// Item name (normalized) -> Riot item id. Several ids can share a name (mode-specific copies,
/// retired items such as the old consumable Stealth Ward 2056 next to the trinket 3340): the
/// one buyable on Summoner's Rift wins, then the lowest id.
pub fn item_ids_by_name(assets: &Assets) -> HashMap<String, i32> {
    let mut out: HashMap<String, i32> = HashMap::new();
    for (&id, it) in &assets.items {
        let rank = |id: i32| (!assets.items[&id].on_rift, id);
        let e = out.entry(norm(&it.name)).or_insert(id);
        if rank(id) < rank(*e) {
            *e = id;
        }
    }
    out
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawGame {
    series_id: String,
    game_id: String,
    date: String,
    started_ms: i64,
    league: String,
    patch: String,
    length_secs: u32,
    player: String,
    team: String,
    champion: String,
    role: String,
    win: bool,
    opponent: String,
    kills: i32,
    deaths: i32,
    assists: i32,
    items: Vec<String>,
    events: Vec<(f64, String, String)>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawDoc {
    schema: u32,
    games: Vec<RawGame>,
}

pub fn parse(body: &str, champs: &Champions, item_ids: &HashMap<String, i32>) -> Result<CompBuilds, String> {
    let raw: RawDoc = serde_json::from_str(body).map_err(|e| format!("unexpected builds file: {e}"))?;
    if raw.schema != 1 {
        return Err(format!("unsupported builds schema {}", raw.schema));
    }
    let mut skipped: Vec<String> = Vec::new();
    let mut item = |name: &str| -> Option<i32> {
        let id = item_ids.get(&norm(name)).copied();
        if id.is_none() && !skipped.iter().any(|s| s == name) {
            skipped.push(name.to_string());
        }
        id
    };
    let mut games = Vec::with_capacity(raw.games.len());
    for g in raw.games {
        let Some(champion_id) = champs.id_from_slug(&g.champion) else { continue };
        let items = g.items.iter().filter_map(|n| item(n)).collect();
        let mut events: Vec<ItemEvent> = g
            .events
            .iter()
            .filter_map(|(secs, action, name)| {
                let action = match action.as_str() {
                    "buy" => ItemAction::Bought,
                    "sell" => ItemAction::Sold,
                    _ => return None,
                };
                Some(ItemEvent { action, ms: (secs.max(0.0) * 1000.0) as u64, item: item(name)? })
            })
            .collect();
        events.sort_by_key(|e| e.ms);
        games.push(CompGame {
            key: format!("{}:{}:{}", g.series_id, g.game_id, g.player),
            date: g.date,
            started_ms: g.started_ms,
            league: g.league,
            patch: g.patch,
            length_secs: g.length_secs,
            player: g.player,
            team: g.team,
            champion_id,
            role: g.role,
            win: g.win,
            opponent_id: champs.id_from_slug(&g.opponent),
            kills: g.kills,
            deaths: g.deaths,
            assists: g.assists,
            items,
            events,
        });
    }
    games.sort_by(|a, b| b.started_ms.cmp(&a.started_ms));
    Ok(CompBuilds { games, skipped_items: skipped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn champs() -> Champions {
        Champions::from_json(
            &json!({"data": {
                "KSante": {"key": "897", "id": "KSante", "name": "K'Sante", "tags": []},
                "Gnar": {"key": "150", "id": "Gnar", "name": "Gnar", "tags": []}
            }}),
            "1",
        )
    }

    fn items() -> HashMap<String, i32> {
        [("Doran's Shield", 1054), ("Health Potion", 2003), ("Plated Steelcaps", 3047)]
            .into_iter()
            .map(|(n, id)| (norm(n), id))
            .collect()
    }

    #[test]
    fn parses_games_and_maps_names() {
        let body = json!({"schema": 1, "games": [
            {"series_id": "1", "game_id": "g", "date": "2025-01-25", "started_ms": 5, "player": "Zeus",
             "champion": "K'Sante", "role": "top", "win": true, "opponent": "Gnar",
             "items": ["Plated Steelcaps", "Mystery Item"],
             "events": [[400, "sell", "Health Potion"], [12, "buy", "Doran's Shield"], [12, "buy", "Mystery Item"]]},
            {"series_id": "1", "game_id": "g", "started_ms": 9, "player": "X", "champion": "Nobody", "role": "top"}
        ]})
        .to_string();
        let b = parse(&body, &champs(), &items()).unwrap();
        assert_eq!(b.games.len(), 1, "unknown champions are left out");
        let g = &b.games[0];
        assert_eq!(g.champion_id, 897);
        assert_eq!(g.opponent_id, Some(150));
        assert_eq!(g.items, vec![3047]);
        assert_eq!(
            g.events,
            vec![
                ItemEvent { action: ItemAction::Bought, ms: 12_000, item: 1054 },
                ItemEvent { action: ItemAction::Sold, ms: 400_000, item: 2003 },
            ]
        );
        assert_eq!(b.skipped_items, vec!["Mystery Item".to_string()]);
        assert_eq!(b.for_champ(897, "top").len(), 1);
        assert_eq!(b.counts("top").get(&897), Some(&1));
        assert!(parse(r#"{"schema": 2, "games": []}"#, &champs(), &items()).is_err());
    }
}
