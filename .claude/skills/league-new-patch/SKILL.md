---
name: league-new-patch
description: What to run, check and ship in the Draftly repo (league-analysis) when a new League of Legends patch goes live. Use when the user says a new patch dropped or is out, asks for a patch-day or patch update routine, mentions a new champion or rework, or asks what to run after a patch.
---

# League new patch

Most of Draftly follows the patch on its own. Balance patches need no commit or release; manual
steps only trigger when champions (or rare season systems) change:

| Change | Manual step |
|---|---|
| Ordinary balance / item / rune patch | Nothing to commit or release. |
| New champion | Label its traits, regenerate `data/champion_traits.json`, test, commit and release. |
| Rework or midscope (changes CC, waveclear, engage, peel, or AD/AP split) | Update its trait sets (and `magic_share_override` if damage type changed), regenerate, release. |
| Rare stat-shard revamp | Update `SHARDS` / `SHARD_ROWS` in `src/domain/ddragon.rs`. |
| New GRID pro snapshot (optional) | Re-run `scripts/pro_aggregate.py` locally (never committed). |

Everything else refreshes by itself:

- **Champions, items, runes, summoners:** the app reads `versions.json` on launch and caches
  `ddragon_<version>.json` and `ddragon_<name>_<version>.json` in `%LOCALAPPDATA%\league-analysis\cache`.
- **Lolalytics (win rates, matchups, builds):** cached 24 hours. The request's `patch` parameter is a
  day count, not a patch number, so no patch string exists to bump.
- **OP.GG season records:** cached 6 hours.
- **Pro builds from op.gg:** cached in memory for 30 minutes.
- **Icons:** served from Data Dragon and CommunityDragon `latest` URLs built from the cached version.

No patch number is hardcoded anywhere in the repo, so there is nothing to bump by hand.

## 1. Confirm the app sees the new patch

Launch the app once (it only checks for a new Data Dragon version on launch), then:

```powershell
python scripts/sync_champion_traits.py --check
```

- `OK: N traits cover all N Data Dragon champions.` means no new champion. Skip to step 4.
- `Missing 1 champions in ...: <name>` means a new champion. Do steps 2 and 3.
- If it still prints the old champion count, Data Dragon has not published the patch yet. Wait and
  run it again later.

`--check` reads the newest `ddragon_*.json` in the local cache, falling back to Data Dragon's live
`versions.json` when the cache is empty, so a stale cache can hide a new champion. The launch in this
step is what refreshes it.

## 2. Label the new champion's traits

Open `scripts/sync_champion_traits.py`. The curated sets near the top are keyed by normalized Data
Dragon id (lowercase letters and digits, so `Kha'Zix` is `khazix` and `Wukong` is `monkeyking`).

For the new champion, decide each of these from its kit:

- `FORCE_RANGED` or `FORCE_MELEE`: only for shapeshifters and champions whose play style differs
  from their listed attack type.
- `CC_OVERRIDE`: `0` for no crowd control at all, otherwise Riot's rating already applies.
- `FRONTLINE_EXTRA` / `FRONTLINE_EXCLUDE`: adjust the class-based frontline flag.
- `ENGAGE`, `DISENGAGE`, `DIVE`, `BACKLINE_ACCESS`, `WAVECLEAR`, `DEPUSH`, `POKE`, `SPLITPUSH`: add the
  id to the sets that apply.
- `PEEL_3`, `PEEL_2`, `PEEL_0`: add the id to one set. Champions in none of them default to `peel = 1`.

Also check two small overrides in `src/domain/champions.rs`:
- `magic_share_override`: add or update an entry if the champion's actual AD/AP split differs from
  Data Dragon's `info.attack` / `info.magic` (e.g. AP-dealing tanks or hybrid marksmen).
- `slug_override`: only needed if Lolalytics uses a different URL slug than the normalized Data
  Dragon id (currently only `"monkeyking" => "wukong"`).

Use a champion with a similar kit as the reference for borderline calls, and keep the champion out of
a set when unsure: the app's comp scoring rewards filling a gap, so a wrong flag is more misleading
than a missing one.

## 3. Regenerate and verify the trait table

```powershell
python scripts/sync_champion_traits.py
python scripts/sync_champion_traits.py --check
git diff --stat data/champion_traits.json
```

- The first command rewrites `data/champion_traits.json`. It needs network access for Meraki and
  CommunityDragon.
- The diff should show only the new champion (plus any set edits you made). A diff that touches many
  champions means an upstream rating changed: read it before committing.
- The table is compiled into the binary with `include_str!`, so this only reaches users with a release.

## 4. Refresh the pro data (optional)

Only when the GRID snapshot has new games. The snapshot is licensed, so nothing it produces is
committed.

```powershell
uv run --with zstandard python scripts/pro_aggregate.py
```

- It writes `competitive.json` and `builds.json` to `%LOCALAPPDATA%\league-analysis\pro\`.
- It uses `../stl-hackathon-2026-grid-starter` next to the repo by default. Set `STL_DATA_DIR` or pass
  `--data-dir` for a snapshot stored elsewhere.
- The default window is every valid game, weighted by a 90-day half-life. Pass `--half-life` to change it.

## 5. Test, release, verify

```powershell
cargo test
cargo build --release
git status --short
```

- `cargo test` must pass before pushing. The release workflow runs it on every push to `main`.
- Check `git status` for local-only edits that must stay out of the commit. `picks_shown` in the
  repo's `config.toml` is the packaged default and a test pins it at 5: set your own value in
  `%LOCALAPPDATA%\league-analysis\config.toml` instead.
- Commit only the files this routine changed (`scripts/sync_champion_traits.py`,
  `data/champion_traits.json`, and `src/domain/champions.rs` / `src/domain/ddragon.rs` if touched)
  and push to `main` (or merge your branch into `main`). Pushing to `main` triggers
  `.github/workflows/release.yml`, which runs `cargo test`, builds the release binary, and publishes
  the Velopack installer and portable ZIP.

After the release, open the app and check one thing per surface:

- Champion icons and the new champion's name render in champ select.
- The Picks tab shows scores and the `Your comp` chips.
- The Build tab shows items and runes.

## Not needed

- Re-running anything for stat tuning, item or rune changes: Data Dragon and Lolalytics cover those.
- Editing README screenshots: refresh them only when the UI changes, with `scripts/capture-readme.ps1`.
- Deleting caches: versioned file names mean an old cache is never read as current data.
