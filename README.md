<div align="center">

<img src="assets/icon.png" width="128" height="128" alt="Draftly icon">

# Draftly

Draft recommendations and matchup-specific builds for League of Legends on Windows.

[![Download for Windows](https://img.shields.io/badge/Download-Windows-ff8a72?style=for-the-badge&labelColor=211a2e)](https://github.com/angelotc/draftly/releases/latest/download/Draftly-win-Setup.exe)&nbsp;&nbsp;
[![Portable ZIP](https://img.shields.io/badge/Portable-ZIP-c4b5fd?style=for-the-badge&labelColor=211a2e)](https://github.com/angelotc/draftly/releases/latest/download/Draftly.zip)&nbsp;&nbsp;
[![Read the guide](https://img.shields.io/badge/Read-Guide-c4b5fd?style=for-the-badge&labelColor=211a2e)](#use)

</div>

---

Recommendations use:

- **Master+ Lolalytics data** for champion strength, matchups, synergies, and builds.
- **Professional play**, optional: pro games are blended into the Master+ numbers (see [Pro data](#pro-data)).
- **Your current draft** for picks and bans that fit your team and account for the opponents you know.
- **Your champion masteries and recent match history** to factor your experience into pick rankings.

![Champ select with Details on: your best picks top to bottom, every matchup and synergy beside them](docs/views/details.png)

## Testimonials

<img src="docs/testimonials/theeos-discord.png" width="700" alt="Theeos on Discord praises Draftly's draft recommendations and built-in builds for everyday players">

<img src="docs/testimonials/bai-hu-x.png" width="700" alt="Bai Hu on X says Draftly helped them find winning picks in champ select">

<details>
<summary>Ranked Solo/Duo match history</summary>

<img src="docs/testimonials/ranked-match-history.png" width="602" alt="Ranked Solo/Duo match history showing ten wins across thirteen games">

</details>

## Install

- Run the **Windows installer** to install for your account without admin rights and get automatic updates.
- Extract the **portable ZIP** and run `Draftly.exe`. Update portable copies manually.

The app is unsigned. If Windows shows an unrecognized app warning, select **More info → Run anyway**.

## Use

The panel first opens at 1280×720 on the right edge of your main monitor and remembers its placement.
Drag any edge or corner to resize it at 16:9. Closing it hides it to the tray, and the next champ select
brings it back.

| Shortcut | Action |
|---|---|
| **Ctrl+Shift+L** | Show or hide the panel from any window, or the overlay in game. Change it in Settings. The keystroke is not swallowed, so it still reaches the focused app. |

Use the tray icon to show or hide the panel, check for updates, open settings, enable Start with Windows, or quit.

### Champ select

The header shows both teams and the draft win estimate. The app switches views as the draft advances.
You can open another available view at any time. Hover a score for its sample size, or click an enemy
champion to correct a guessed lane. The step row marks the current step with a dot and shows bans and
the enemy team's damage split.

#### Ban phase

<img src="docs/views/bans.png" alt="Bans: ban candidates with how your likely picks and your team's hovers do against each">

Bans rank by how often you might face a champion and how much it threatens your likely picks and
your teammates' hovers. The detail panel explains the top ban.

#### Picks

<img src="docs/views/picks.png" alt="Picks: your top five picks, each with a score and one short reason">

One Picks view covers the whole pick phase. It shows your top five picks, each with a score and the
single biggest reason behind it. Change how many are listed with **Picks shown** in Settings. Click a
pick to open its detail panel with the underlying win-rate changes, and click it again to close it.
The rankings freeze when you lock in.

<img src="docs/views/blind.png" alt="Picks while your lane opponent is unknown: the blind-safe ranking with each pick's hardest matchup">

While your lane opponent is unknown, the view opens on **Blind-safe**, which ranks picks by strength,
team fit, and counter risk and names each pick's hardest matchup. Switch to **Best matchup** to see the
ranking against the enemies picked so far. Once your lane opponent is picked, only the matchup ranking
remains. Tune the blind ranking under `[blind]` in `config.toml`.

<img src="docs/views/details.png" alt="Picks with Details on: every matchup and synergy beside each pick">

Turn on **Details** for the full breakdown: strength, every matchup and synergy, and your own
experience, with each row adding up to its score. In the blind-safe ranking, Details compares the
average matchup with the worst matchups that make up 15% of opponent picks. The app remembers the
toggle.

When the pros have played your lane, two things from the GRID pro data (see [Pro data](#pro-data)) show
up here:

- **Pro counter-pick answers.** Once your lane opponent is picked and before you lock in, a strip above
  the picks reads "Pros answer *champion* with:" and lists up to five champions the opposing laner picked
  in response, most played first. Each shows its share of the answers, its win rate and the raw games
  (`n`). The win rate is pulled toward 50% by `n / (n + 10)`, so one lucky game does not read as 100%;
  hover for the unshrunk figure. An answer with fewer than 3 games is dimmed. A pick that makes up at
  least 10% of the answers with at least 3 games also gets a **Pro answer** tag in the list. This
  never changes the scores.
- **Pro blind-pick safety.** In the blind-safe ranking, how pros fared when they picked a champion
  before their lane opponent moves its score by `blind_weight * (blind win rate - 50) * g / (g + blind_k)`,
  `g` being the recency-weighted blind games. The default `blind_weight` of 0.25 turns a well-sampled
  +5 point blind win rate into about +1 score point. With Details on, the pick shows
  "Pro blind: +1.2 (first-round 34%, n=41)" under its name: the score contribution, the share of its
  pro picks made in the first pick phase, and the raw blind games. Picks without pro blind games are
  unchanged. Set both under `[pro]`.

#### Build

<img src="docs/views/build.png" alt="Build: rune page, spells, skills and items with their edge vs your lane">

After lock-in, see runes, summoner spells, skill order, and items. Each option's Δ shows how much
better it performs against this draft than usual, in win-rate points adjusted for sample size. Hover
an option for details. Hover **+N more** to see additional items for a slot.

##### Pro games

Open the **Pro builds** tab in champ select (it turns on as soon as you hover a champion), or switch
the Build tab to **Pro games** after lock-in, to see recent solo-queue games of professional players on your
champion in your role, from op.gg. A summary of the loaded games (keystone, core items and more) sits
above the list of games. Turn on the **vs opponent** filter to keep only games against your lane
opponent's champion (it needs a known opponent), expand a game for its runes, spells, final items,
KDA, CS and lane opponent, and scroll down for older games (pages load as you reach the end). An expanded game also loads its
**Item build** from op.gg: the purchase order grouped by game minute (repeat buys show a count, sold
items are greyed with a red cross) and the skill level-up order. **Open on op.gg** jumps to the full
page. The same panel is in the in-game overlay, and out of game in **Blind picks**: switch its side
panel from **Details** to **Pro games** and pick a champion on the chart and a role. Choose the region with `probuilds_region` (`kr`,
`euw` or `na`; `kr` by default).

##### Pro builds

The idle panel's **Pro builds** tab lists every champion for a role, most played first (with its
competitive game count), with a search box. Click one to see its builds: **Solo queue** is the op.gg
panel above, and **Competitive** lists the pro league games from the GRID data with player, team,
league, KDA, final items and, when expanded, the timed item build. Competitive needs the
`builds.json` that `scripts/pro_aggregate.py` writes next to the pro aggregate (see
[Pro data](#pro-data)); it stays on your computer.

### In game

<img src="docs/views/ingame.png" width="592" alt="In game: your build beside all 10 players">

In borderless or windowed mode, an overlay sits along the right edge of the game without taking
focus. See your gold and remaining item options, with each item's win rate and Δ by enemy lane.
Alongside the build, see all 10 players' ranks, season records, champion stats, and recent results.

For a full-screen overlay, open League's **Video** settings and set **Window Mode** to
**Borderless**. In exclusive fullscreen, Alt+Tab to the Draftly panel, or open it from the
system tray, to see the live build and roster.

Enemies who are ahead in levels and items count for more when the build is weighted, and are marked
**Fed**; ones who are behind count for less and are marked **Behind**. An enemy who is far ahead
is weighted even outside your usual lanes. Turn this off with `threat_scaling = false`.

### Between games

<img src="docs/views/explore.png" alt="The blind-pick explorer">

The blind-pick explorer plots champion strength against counter risk for any role and defaults to
your most-played role. Click a champion to see its worst counters. The app preloads stats for
your usual roles and switches to your selected roles when you queue.

#### Draft review

<img src="docs/views/review.png" alt="Draft review: your recent drafts, each pick's score for you, and the board and options when you locked in">

**Draft review** grades your last 30 drafts. Each one shows the champion you locked, the result,
and your pick's score for you, marked **Best** when it was the top option you had. Up top, see how
often you took your best pick, the average score you left on the table, and your record.

Click a draft to see the board when you picked, your pick beside the best pick for you and for
anyone, and the full table of options with their **For anyone**, **Comfort** and **For you**
scores. Drafts saved before a review existed are rebuilt from the saved draft with today's stats
and marked **rebuilt**. History follows the account you're logged into, so an alt's drafts never
mix with your main's.

## Pro data

The app has one tier, **All**: Master+ (Lolalytics) with professional play blended in. Every
blended value (win rate, matchup, synergy, pick rate) moves from its Master+ value toward the pro
value by `share * g / (g + k)` of the gap, where `g` is the pro games behind that value, `share` is
0.25 and `k` is 10 (recency-weighted pro games): a handful of pro games barely moves anything and a deep sample closes at most a
quarter of the gap. Picks, bans, the blind-pick explorer and the draft estimate use the blend;
builds always come from Master+ and say so.

The blend needs an aggregate built from the GRID LoL snapshot. The snapshot is licensed
hackathon data, so it is not shipped and nothing derived from it is committed:

```powershell
pip install zstandard
git clone --filter=blob:none --no-checkout https://github.com/cloud9esports/stl-hackathon-2026-grid-starter ../stl-hackathon-2026-grid-starter
git -C ../stl-hackathon-2026-grid-starter sparse-checkout set lol meta
git -C ../stl-hackathon-2026-grid-starter checkout
python scripts/pro_aggregate.py        # writes competitive.json and builds.json in %LOCALAPPDATA%\league-analysis\pro\
```

The script takes the last 90 days ending at the newest game (`--days`), every league, infers each
player's role from positions and minion kills, and drops a game it cannot resolve. Point
`STL_DATA_DIR` or `--data-dir` at a snapshot stored elsewhere. Without the file the app uses
Master+ alone.

The same aggregate feeds the pro counter-pick answers and the pro blind-pick safety described under
[Picks](#picks). The GRID data is licensed for local use only: the app never ships it, uploads it or
includes it in the installer, and the aggregate stays on your machine.

## Settings

<img src="docs/views/settings.png" width="480" alt="Settings in the plum and lavender theme">

Open **Settings** from the tray or the title bar gear. Saved changes apply immediately. The installed
app stores settings and advanced options in `%LOCALAPPDATA%\league-analysis\config.toml`.

| Key | Default | Purpose |
|---|---|---|
| `picks_shown` | 5 | How many picks each ranking lists (1 to 15). |
| `[hotkeys]` | | `toggle`: the show or hide shortcut, such as `ctrl+shift+l`. Use Ctrl, Shift or Alt with a letter or digit, or an F-key alone. |
| `min_pick_rate` | 1.0 | Minimum candidate pick rate (%). Lower it for off-meta picks. |
| `comfort_only` | false | Only recommend champions you've played. |
| `threat_scaling` | true | In game, weight enemies who are ahead more in the build and ones who are behind less. |
| `[comfort]` | | `weight` (0 = off), `k`, `history`, `half_life`, `min_games`, `mastery`, `mastery_cap`, `cap` (1.5: most your record and mastery can add or remove in total) |
| `[weights.<role>]` | | Per-role lane weights. |
| `[build_weights.<role>]` | | Which enemies build Δs are measured against, and their weights. |
| `build_min_games` | 20 | Ignore an enemy's Δ for an option below this many games. |
| `ingame_scale` | 1.0 | Overlay size multiplier, on top of scaling with game resolution. |
| `[odds]` | | Draft win estimate weights. |
| `[pro]` | | Pro data blend: `path` to the aggregate (empty = the default location), `share` (0.25: most of the Master+/pro gap pro data can close), `k` (10: blend shrinkage, recency-weighted pro games at which half of `share` is reached), `blind_weight` (0.25: score points per point of pro blind win rate over 50%; 0 = off), `blind_k` (10: blind games at which that win rate has moved half way). |
| `probuilds_region` | kr | Region (`kr`, `euw` or `na`) of the pro-player games on the Build tab and in the in-game overlay. |
| `record_games` | false | Save raw in-game data to one `.jsonl` per game in `recordings\` every `record_every` seconds (15 by default). |

## How picks are scored

Each candidate gets one score in win-rate points.

```
score(c) = base + Σ vs + Σ with + you + mastery

base    = shrink(wr(c) − avg_wr, games(c), k)                   × w_base
vs      = shrink(Δ(c vs enemy in lane L), games, k)             × w_enemy[L]   each known enemy
with    = shrink(Δ(c with ally in lane L), games, k)            × w_ally[L]    each ally (× 0.5 if hovered)
you     = shrink(your_wr(c) − wr(c), your_games(c), 40) × 0.5   × w_comfort   (3+ games)
mastery = min(0.15 × ln(1 + points / 1000), 1.0)                × w_comfort

you + mastery together are clamped to ±cap (1.5); if they exceed it both are scaled down equally

shrink(δ, n, k) = δ × n / (n + k)     k = 500: a 500-game sample counts half
your games are weighted 0.5^(age / half_life), half_life = 90 days
```

- **Δ** is the normalized Lolalytics delta. It measures how much better `c` does with or against
  another champion than their individual win rates predict.
- **wr, games, avg_wr** use Master+ data for your role over the last 14 days, pulled toward the pro values as described in [Pro data](#pro-data).

| Lane weight | your lane | duo lane (bot/sup) | jungle | other |
|---|---|---|---|---|
| `w_enemy` | 1.0 | 1.0 | 0.5 | 0.3 |
| `w_ally` | – | 1.0 | 0.5 | 0.3 |

- **Ban threat** = `pick_rate × (harm to your picks + harm to each teammate's hover + strength × w_enemy)`, summed over lanes. Harm to your picks is averaged (you play one); each hover counts in full, with that teammate's own lane weights.
- **Build Δ** = `shrink((wr_option_vs − wr_vs) − (wr_option − wr), games, 300)`, hidden under 20 games (`build_min_games`).
- **Draft win estimate**: champion strength (half weight) + cross-team matchups (1.0 same lane, 0.7
  bot duos, 0.35 other) + synergy (half weight), capped 25–75%. Calibrate it on your own drafts with
  `scripts/backtest.py`, which fits `cal_a`/`cal_b` for `[odds]` in the config (the estimate then
  passes through `sigmoid(cal_a · total + cal_b)` instead of the cap).

## Data sources

```mermaid
flowchart LR
    subgraph Local["User's Computer"]
        App["Draftly"]
        LCU["League Client API (LCU, localhost)"]
        Live["Live Client Data API (127.0.0.1:2999)"]
        Cache[("Local Disk Cache")]
        DB[("SQLite DB")]

        LCU -->|"Draft, lobby, mastery, history"| App
        Live -->|"Live gold, items, players"| App
        App <-->|"Drafts & match history"| DB
        Cache <--> App
    end

    subgraph External["External APIs"]
        Lola["Lolalytics"]
        Opgg["OP.GG"]
        DDragon["Data Dragon & CommunityDragon"]
        GH["GitHub Releases"]
    end

    Lola -->|"Win rates, matchups, builds (24h)"| Cache
    Opgg -->|"Season records (6h)"| Cache
    DDragon -->|"Champion, item & rune assets"| Cache
    GH -->|"Auto-updates"| App
```

| API | Used for |
|---|---|
| [League Client API](https://developer.riotgames.com/docs/lol#league-client-api) (local, read-only) | Draft, lobby, patch, match history, mastery, and public player profiles. |
| [Live Client Data API](https://developer.riotgames.com/docs/lol#game-client-api) (`127.0.0.1:2999`) | Your items, gold, and level, plus all players' champions and positions. No enemy items or timers are read. |
| [Lolalytics](https://lolalytics.com) (unofficial) | Win rates, matchups, synergies, and builds. Cached for 24 hours. |
| [OP.GG](https://op.gg) (unofficial) | Season solo queue records for each player's current champion. Cached for 6 hours. Disable with `opgg = false`. |
| [Data Dragon](https://ddragon.leagueoflegends.com) + [CommunityDragon](https://raw.communitydragon.org) | Champion, item and rune data and images |
| GitHub Releases (via [Velopack](https://velopack.io)) | Auto-updates |

Nothing is injected into the client or the game.

## Performance

Idle measurements for the original Python app and the current native Rust app on Windows 11 used a
5-second settle and a 5-second sample.

| Runtime | Processes | Working Set | Private Mem | Idle CPU (% of 1 core) |
|---|---:|---:|---:|---:|
| **Python + WebView2** *(live tree, idle)* | 8 | 149.5–309.7 MB | 580.4–641.5 MB | 7.17% |
| **Rust (`egui`)** — Out of game *(draft)* | 1 | 126.9 MB | 116.4 MB | 3.43% (`0.21%` total) |
| **Rust (`egui`)** — In game *(overlay)* | 1 | 107.1 MB | 120.5 MB | 0.00% |

## Develop

```powershell
cargo run --release                                               # live
cargo run -- --record drafts/x.jsonl                              # live + record
cargo run -- --replay drafts/x.jsonl                              # replay
cargo run -- --simulate --role support --allies jinx --enemies nautilus
cargo run -- --simulate --role support --items 3158,3109          # in-game window: build for items held
cargo run -- --simulate --role support --players                  # in-game window: players from tests/fixtures/players
cargo test
cargo build --release
cargo install --path . --force
```

To refresh all eight README screenshots on Windows, run `cargo build`, then
`powershell -File scripts/capture-readme.ps1`. The script seeds a separate preview data
folder from your existing cache and captures the app without using your live settings.

A weekly scheduled task (`scripts/register-prune-task.ps1`, Sunday 03:00) runs
`scripts/prune-target.ps1`, which keeps `target/` small:

- It keeps only the newest incremental session per crate and deletes crate caches unused for 14 days (`-StaleDays`).
- It runs `cargo clean` when `target/` is still over 6 GB (`-MaxGB`).
- It skips the run while `cargo`, `rustc`, or a `target/` build of the app is running.
- It logs each run to `%LOCALAPPDATA%\league-analysis\prune-target.log`.

Run `powershell -File scripts/prune-target.ps1 -WhatIf` to preview a prune, or
`powershell -File scripts/register-prune-task.ps1 -Unregister` to remove the task.

A push that changes only `README.md` skips the release build. Other pushes to `main` run
`cargo test`, build the release binary, and publish version `0.1.<run>` with the Velopack
installer, update feed, and portable ZIP.

| Path | |
|---|---|
| [src/main.rs](src/main.rs) | Entry point: `eframe` windows, deferred overlay viewport, CLI simulation/replay, hotkeys |
| [src/domain/](src/domain/) | Config (`config.toml`), LCU/live state parsing, builds, scoring, blind-pick report |
| [src/data/](src/data/) | League client (`lcu.rs`), lolalytics, Data Dragon, op.gg, HTTP/disk cache, SQLite `store.rs` |
| [src/engine/](src/engine/) | `controller.rs` (client updates → screen updates), `recommender.rs`, `views.rs` |
| [src/ui/](src/ui/) | Native `egui` views: `client_view.rs`, `explore_view.rs`, `bans_view.rs`, `picks_view.rs`, `build_view.rs`, `game_view.rs`, `settings_view.rs` |
| [src/win32.rs](src/win32.rs), [src/tray.rs](src/tray.rs), [src/images.rs](src/images.rs) | Win32 window placement/16:9 lock/hotkeys, system tray, async image cache |

## Legal

Draftly isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or
anyone officially involved in producing or managing Riot Games properties. Riot Games, and all
associated properties are trademarks or registered trademarks of Riot Games, Inc.
