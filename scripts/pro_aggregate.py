#!/usr/bin/env python3
"""Aggregate the GRID LoL snapshot into the pro data behind Draftly's Competitive and All tiers.

Reads the hackathon snapshot (``meta/games.csv`` and the ``lol/`` event feeds), infers every
player's role, and tallies picks, wins, matchups and synergies per role. Every valid game counts,
weighted by recency: a game ``age`` days before the newest game in the snapshot has weight
``0.5 ** (age / half_life)``, so ``--half-life`` days old counts half as much as the newest game.
Writes one JSON file the app loads at startup. The snapshot is licensed, so nothing derived from
it belongs in git: the default output lives under %LOCALAPPDATA%.

Draft order comes from each game's ``draftActions`` picks, ordered by ``sequenceNumber``, and is
only used for games with exactly ten picks whose champions match the roster (other games still
count for everything else). Those draft tables use weighted counts as floats (3 decimals, entries
under 0.01 dropped) plus raw unweighted game counts ``n``. ``responses`` maps role -> first champion
(picked earlier in that lane matchup) -> response champion (the opposing player's pick in the same
lane) -> [win rate 0-100 of the response champion, games, n]. ``response_totals`` maps role -> first
champion -> [games, n] for games in which it was picked first and answered. ``blind`` maps role ->
champion -> {games, n, blind_games (picked before its lane opponent), blind_n, blind_wr (win rate
0-100 in those blind games, null when blind_games is under 0.01), first_round (share 0-1 of its picks
inside the first six picks of the draft)}.

    uv run --with zstandard python scripts/pro_aggregate.py [--data-dir DIR] [--out FILE] [--builds-out FILE] [--half-life DAYS]

The same run also writes ``builds.json`` (``--builds-out``): one entry per player per kept game with
the final items and the timed buy and sell events, undos applied. An item event's in-game second is
the game clock its envelope's ``seriesState`` carries (it matches the tracked game-clock events to
within a second, so pauses are already accounted for); the item's name is the event target's name,
else looked up by item UUID in the full series states.

Needs Python 3.10+. Run it with uv (not pip): ``--with zstandard`` provides the zstd decoder.
"""
from __future__ import annotations

import argparse
import csv
import io
import json
import math
import os
import re
import statistics
import sys
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

try:
    import zstandard
except ImportError:
    sys.exit(
        "zstandard is required: run `uv run --with zstandard python scripts/pro_aggregate.py`"
    )

SCHEMA = 1
DEFAULT_HALF_LIFE = 90.0
MAP = "Summoner's Rift"
# Draftly's five roles, in the order `assign_roles` returns them.
ROLES = ("top", "jungle", "middle", "bottom", "support")
# Opponent and ally win-rate edges shrink by g / (g + STRENGTH_K) games, as in Draftly's pair deltas.
# g is the weighted game count, so old games shrink less than they would under a hard cutoff.
STRENGTH_K = 20.0
# A support's lane minion kills are at most this share of the next-lowest player's.
SUPPORT_CS_RATIO = 0.6
# In-game seconds during which a laner's positions count, and how many they need.
LANE_CLOCK = (60.0, 420.0)
MIN_LANE_POINTS = 2
# Both fountains: a position there is a recall, not a lane.
BASE_BLUE = (1800.0, 1800.0)  # x below, y below
BASE_RED = (13000.0, 13000.0)  # x above, y above
FULL_STATE = (b'"includesFullState":true', b'"includesFullState": true')


def default_data_dir() -> Path:
    env = os.environ.get("STL_DATA_DIR")
    if env:
        return Path(env)
    # ../stl-hackathon-2026-grid-starter, next to the repo.
    return Path(__file__).resolve().parents[2] / "stl-hackathon-2026-grid-starter"


def default_out() -> Path:
    base = os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local"
    return Path(base) / "league-analysis" / "pro" / "competitive.json"


def parse_time(text: str) -> datetime:
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def valid_games(meta: Path) -> list[tuple[datetime, dict]]:
    """Every valid, finished game on Summoner's Rift in the snapshot, with its start time."""
    with open(meta / "games.csv", encoding="utf-8", newline="") as fh:
        valid = []
        for row in csv.DictReader(fh):
            if (
                row["title"] == "lol"
                and row["map"] == MAP
                and row["session_valid"] == "True"
                and row["finished"] == "True"
                and row["winner_team_id"].strip()
                and row["started_at"].strip()
            ):
                valid.append((parse_time(row["started_at"]), row))
    return valid


def recency_weight(at: datetime, newest: datetime, half_life: float) -> float:
    """Weight of a game started at `at`: halves every `half_life` days before the newest game."""
    age_days = (newest - at).total_seconds() / 86400.0
    return 0.5 ** (age_days / half_life)


def read_feed(path: Path):
    """(most complete series state, position samples by (game id, player id)) of one event feed.

    Each line is an envelope holding a few events. Only lines that can carry a full series state
    or a player position are parsed; the rest is skipped by looking at the raw bytes.
    """
    state = None
    samples = defaultdict(list)
    with open(path, "rb") as fh:
        stream = io.BufferedReader(zstandard.ZstdDecompressor().stream_reader(fh), buffer_size=1 << 20)
        for line in stream:
            if any(marker in line for marker in FULL_STATE):
                for event in json.loads(line).get("events") or []:
                    games = (event.get("seriesState") or {}).get("games") or []
                    if games and (state is None or len(games) >= len(state["games"])):
                        state = event["seriesState"]
            elif b'"position"' in line and b'"clock"' in line:
                for event in json.loads(line).get("events") or []:
                    actor = event.get("actor") or {}
                    games = (event.get("seriesState") or {}).get("games") or []
                    if actor.get("type") != "player" or not games:
                        continue
                    pos = ((actor.get("state") or {}).get("game") or {}).get("position") or {}
                    clock = (games[0].get("clock") or {}).get("currentSeconds")
                    key = (games[0].get("id"), actor.get("id"))
                    if clock is None or not all(key) or pos.get("x") is None or pos.get("y") is None:
                        continue
                    samples[key].append((float(clock), float(pos["x"]), float(pos["y"])))
    return state, samples


def in_base(x: float, y: float) -> bool:
    return (x < BASE_BLUE[0] and y < BASE_BLUE[1]) or (x > BASE_RED[0] and y > BASE_RED[1])


def assign_roles(team: list[dict]) -> tuple[list[int], str]:
    """Player indices of (top, jungle, middle, bottom, support) for one five-player team.

    Returns ([], reason) when the roles cannot be pinned down; the caller drops the game.
    """
    if len(team) != 5:
        return [], "team does not have five players"
    jungle = max(range(5), key=lambda i: team[i]["neutral"])
    rest = sorted((i for i in range(5) if i != jungle), key=lambda i: team[i]["lane"])
    if team[rest[0]]["lane"] > SUPPORT_CS_RATIO * max(team[rest[1]]["lane"], 1.0):
        return [], "support unclear"
    spots = {}
    for i in rest[1:]:
        points = [
            (x, y)
            for clock, x, y in team[i]["samples"]
            if LANE_CLOCK[0] <= clock <= LANE_CLOCK[1] and not in_base(x, y)
        ]
        if len(points) < MIN_LANE_POINTS:
            return [], "too few positions"
        spots[i] = (
            statistics.median(x for x, _ in points),
            statistics.median(y for _, y in points),
        )
    # The top lane runs along the upper-left edge of the map and the bottom lane along the
    # lower-right one, for both sides.
    top = max(spots, key=lambda i: spots[i][1] - spots[i][0])
    bottom = max(spots, key=lambda i: spots[i][0] - spots[i][1])
    if top == bottom:
        return [], "lanes unclear"
    middle = next(i for i in spots if i not in (top, bottom))
    return [top, jungle, middle, bottom, rest[0]], ""


def team_players(team: dict, game_id: str, samples: dict) -> list[dict]:
    """One team's players: champion, lane and neutral minion kills, position samples."""
    out = []
    for p in team.get("players") or []:
        lane = neutral = 0
        for unit in p.get("unitKills") or []:
            count = int(unit.get("count") or 0)
            if unit.get("unitName") == "minion":
                lane += count
            elif unit.get("unitName") == "neutralMinion":
                neutral += count
        out.append(
            {
                "champ": ((p.get("character") or {}).get("name") or "").strip(),
                "lane": lane,
                "neutral": neutral,
                "samples": samples.get((game_id, p.get("id")), []),
            }
        )
    return out


def game_sides(game: dict | None, game_id: str, samples: dict):
    """The two teams of one game as ([(role, champion)], won), or the reason it cannot be used."""
    if game is None:
        return "missing from final state"
    teams = game.get("teams") or []
    if len(teams) != 2:
        return "not a two-team game"
    sides = []
    for team in teams:
        players = team_players(team, game_id, samples)
        order, reason = assign_roles(players)
        if not order:
            return reason
        if not all(players[i]["champ"] for i in order):
            return "missing champion"
        sides.append(([(role, players[i]["champ"]) for role, i in zip(ROLES, order)], bool(team.get("won"))))
    if sum(won for _, won in sides) != 1:
        return "no winner"
    return sides


def tally(weighted):
    """Weighted picks and wins per (role, champion), and weighted pair games and pair wins.

    `weighted` is a list of ((team A, team B), weight); a team is ([(role, champion)], won).
    """
    picks, wins = Counter(), Counter()
    pair_n = {"matchups": Counter(), "synergies": Counter()}
    pair_w = {"matchups": Counter(), "synergies": Counter()}
    for (a, b), weight in weighted:
        for mine, theirs in ((a, b), (b, a)):
            won = mine[1]
            for role, champ in mine[0]:
                picks[(role, champ)] += weight
                wins[(role, champ)] += weight * won
                for other_role, other in theirs[0]:
                    pair_n["matchups"][(role, champ, other_role, other)] += weight
                    pair_w["matchups"][(role, champ, other_role, other)] += weight * won
                for other_role, other in mine[0]:
                    if other_role != role:
                        pair_n["synergies"][(role, champ, other_role, other)] += weight
                        pair_w["synergies"][(role, champ, other_role, other)] += weight * won
    return picks, wins, pair_n, pair_w


# The first pick phase: the first six picks of a draft, in pick order.
PICK_PHASE = 6


def draft_order(game: dict | None, sides: list):
    """The ten picks of one game in pick order as (side, role, champion), or the reason they are unusable.

    `sides` is game_sides' result, in the same order as the game's teams. Champion names are
    stripped like the roster's, so a pick matches its player's champion by exact name.
    """
    if game is None:
        return "missing from final state"
    ids = [team.get("id") for team in game.get("teams") or []]
    actions = [a for a in game.get("draftActions") or [] if a.get("type") == "pick"]
    if len(actions) != 10 or any(a.get("sequenceNumber") is None for a in actions):
        return "draft incomplete"
    picks = []
    for action in sorted(actions, key=lambda a: a["sequenceNumber"]):
        drafter = (action.get("drafter") or {}).get("id")
        if drafter not in ids:
            return "pick drafter unknown"
        side = ids.index(drafter)
        champ = ((action.get("draftable") or {}).get("name") or "").strip()
        role_of = {name: role for role, name in sides[side][0]}
        if champ not in role_of:
            return "pick not on roster"
        picks.append((side, role_of[champ], champ))
    if sorted(side for side, _, _ in picks) != [0] * 5 + [1] * 5 or len({c for _, _, c in picks}) != 10:
        return "draft sides unclear"
    return picks


# Weighted draft counts below this are dropped; anything at least this large is kept, rounded to 3 places.
KEEP = 0.01


def tally_draft(drafted) -> dict:
    """Draft-order tallies. `drafted` holds (picks in order, winning side, weight) per game.

    Every count comes twice: weighted (floats) under the plain name and raw (unweighted game
    counts) under a `raw_` prefix.
    """
    t = {name: Counter() for name in (
        "picks", "first_pick", "blind_n", "blind_w", "resp_n", "resp_w", "first_total",
        "raw_picks", "raw_blind", "raw_resp", "raw_first",
    )}
    for picks_in_order, won_side, weight in drafted:
        for n, (_, role, champ) in enumerate(picks_in_order):
            t["picks"][(role, champ)] += weight
            t["raw_picks"][(role, champ)] += 1
            if n < PICK_PHASE:
                t["first_pick"][(role, champ)] += weight
        for role in ROLES:
            slot = {side: (n, champ) for n, (side, r, champ) in enumerate(picks_in_order) if r == role}
            for side in (0, 1):
                n, champ = slot[side]
                if n < slot[1 - side][0]:  # picked before the lane opponent: a blind pick
                    t["blind_n"][(role, champ)] += weight
                    t["raw_blind"][(role, champ)] += 1
                    t["blind_w"][(role, champ)] += weight * (side == won_side)
            early = min((0, 1), key=lambda s: slot[s][0])
            first, response = slot[early][1], slot[1 - early][1]
            key = (role, first, response)
            t["resp_n"][key] += weight
            t["raw_resp"][key] += 1
            t["resp_w"][key] += weight * ((1 - early) == won_side)
            t["first_total"][(role, first)] += weight
            t["raw_first"][(role, first)] += 1
    return t


def draft_tables(drafted) -> dict:
    """The "responses", "response_totals" and "blind" keys of the output document.

    Weighted counts are floats rounded to 3 places and dropped below KEEP; raw `n` fields are
    unweighted game counts.
    """
    t = tally_draft(drafted)
    responses = {role: {} for role in ROLES}
    response_totals = {role: {} for role in ROLES}
    for key in sorted(t["resp_n"]):
        n = t["resp_n"][key]
        if n < KEEP:
            continue
        role, first, response = key
        wr = r3(100.0 * t["resp_w"][key] / n)
        responses[role].setdefault(first, {})[response] = [wr, r3(n), t["raw_resp"][key]]
    for key in sorted(t["first_total"]):
        n = t["first_total"][key]
        if n < KEEP:
            continue
        role, first = key
        response_totals[role][first] = [r3(n), t["raw_first"][key]]
    blind = {role: {} for role in ROLES}
    for key, n in sorted(t["picks"].items(), key=lambda kv: (ROLES.index(kv[0][0]), -kv[1], kv[0][1])):
        if n < KEEP:
            continue
        bn = t["blind_n"][key]
        blind[key[0]][key[1]] = {
            "games": r3(n),
            "n": t["raw_picks"][key],
            "blind_games": r3(bn),
            "blind_n": t["raw_blind"][key],
            "blind_wr": r3(100.0 * t["blind_w"][key] / bn) if bn >= KEEP else None,
            "first_round": r3(t["first_pick"][key] / n),
        }
    return {"responses": responses, "response_totals": response_totals, "blind": blind}


def r3(x: float) -> float:
    return round(x, 3)


def whole(x: float) -> int:
    """Weighted count as an integer; half rounds up, so anything at least 0.5 is at least 1."""
    return int(math.floor(x + 0.5))


def build_document(
    weighted, series_count: int, first: datetime, last: datetime, half_life: float, drafted
) -> dict:
    games = len(weighted)
    total = sum(weight for _, weight in weighted)
    picks, wins, pair_n, pair_w = tally(weighted)
    for role in ROLES:
        n = sum(v for (r, _), v in picks.items() if r == role)
        w = sum(v for (r, _), v in wins.items() if r == role)
        if not (math.isclose(n, 2 * total, rel_tol=1e-9) and math.isclose(w, total, rel_tol=1e-9)):
            raise AssertionError(f"{role}: {n:.3f} picks and {w:.3f} wins across {total:.3f} weighted games")

    wr = {key: 100.0 * wins[key] / n for key, n in picks.items()}
    strength = {key: (wr[key] - 50.0) * n / (n + STRENGTH_K) for key, n in picks.items()}
    order = sorted(picks, key=lambda key: (-picks[key], ROLES.index(key[0]), key[1]))
    rows = {role: {} for role in ROLES}
    champs = {role: {} for role in ROLES}
    for key in order:
        role, champ = key
        count = whole(picks[key])
        if count == 0:
            continue
        rows[role][champ] = {"pr": r3(100.0 * picks[key] / total), "games": count, "avg_wr_delta": r3(wr[key] - 50.0)}
        champs[role][champ] = {"wr": r3(wr[key]), "games": count, "matchups": {}, "synergies": {}}
    for kind in ("matchups", "synergies"):
        sign = -1.0 if kind == "matchups" else 1.0
        for key, n in sorted(pair_n[kind].items()):
            count = whole(n)
            if count == 0:
                continue
            role, champ, other_role, other = key
            w = 100.0 * pair_w[kind][key] / n
            entry = champs[role][champ][kind].setdefault(other_role, {})
            entry[other] = [r3(w), count, r3((w - wr[(role, champ)]) + sign * strength[(other_role, other)])]
    return {
        "schema": SCHEMA,
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "first_game": first.strftime("%Y-%m-%d"),
        "last_game": last.strftime("%Y-%m-%d"),
        "half_life_days": half_life,
        "games": games,
        "effective_games": whole(total),
        "series": series_count,
        "rows": rows,
        "champs": champs,
        **draft_tables(drafted),
    }


BUY_EVENTS = {"player-purchased-item": ("buy", False), "player-!purchased-item": ("buy", True),
              "player-sold-item": ("sell", False), "player-!sold-item": ("sell", True)}
ITEM_MARKERS = (b'-purchased-item"', b'-sold-item"')


def item_names(state: dict | None, names: dict) -> None:
    """Add every inventory item's UUID -> name of a series state to `names`."""
    for game in (state or {}).get("games") or []:
        for team in game.get("teams") or []:
            for p in team.get("players") or []:
                for item in (p.get("inventory") or {}).get("items") or []:
                    if item.get("id") and item.get("name"):
                        names[item["id"]] = item["name"]


def read_builds(path: Path):
    """Item events of one feed: ({(game id, player id): [[second, action, name]]}, drop counters).

    A second is the integer game clock of the event's own seriesState. Undone events (`!`) remove
    the latest matching earlier event of the same player, item and action.
    """
    names: dict[str, str] = {}
    raw = []  # (game id, player id, action, undo, uuid, name hint, second)
    drops = Counter()
    with open(path, "rb") as fh:
        stream = io.BufferedReader(zstandard.ZstdDecompressor().stream_reader(fh), buffer_size=1 << 20)
        for line in stream:
            if any(marker in line for marker in FULL_STATE):
                for event in json.loads(line).get("events") or []:
                    item_names(event.get("seriesState"), names)
            if not any(marker in line for marker in ITEM_MARKERS + (b'-!purchased-item"', b'-!sold-item"')):
                continue
            for event in json.loads(line).get("events") or []:
                kind = BUY_EVENTS.get(event.get("type"))
                actor = event.get("actor") or {}
                if kind is None or actor.get("type") != "player":
                    continue
                target = event.get("target") or {}
                games = (event.get("seriesState") or {}).get("games") or []
                game = games[0] if games else {}
                second = (game.get("clock") or {}).get("currentSeconds")
                if not game.get("id") or second is None:
                    drops["no game or clock"] += 1
                    continue
                hint = (target.get("state") or {}).get("name") or (target.get("stateDelta") or {}).get("name")
                raw.append((game["id"], actor.get("id"), kind[0], kind[1], target.get("id"), hint, max(0, int(second))))
    events = defaultdict(list)
    for gid, pid, action, undo, uuid, hint, second in raw:
        name = hint or names.get(uuid)
        if not name:
            drops["unknown item"] += 1
            continue
        mine = events[(gid, pid)]
        if undo:
            for i in range(len(mine) - 1, -1, -1):
                if mine[i][1] == action and mine[i][2] == name:
                    del mine[i]
                    break
            else:
                drops["undo without match"] += 1
        else:
            mine.append([second, action, name])
    return events, drops


def short_patch(*candidates: str) -> str:
    """The first candidate that reads like a patch, as major.minor."""
    for text in candidates:
        m = re.match(r"\s*(\d+)\.(\d+)", text or "")
        if m:
            return f"{m.group(1)}.{m.group(2)}"
    return ""


def build_entries(game: dict, row: dict, at: datetime, league: str, events: dict, samples: dict) -> list[dict]:
    """The ten per-player build entries of one kept game (its roles were already resolved)."""
    gid = row["game_id"]
    teams = []
    for team in game["teams"]:
        players = team_players(team, gid, samples)
        order, _ = assign_roles(players)
        teams.append((team, {role: team["players"][i] for role, i in zip(ROLES, order)}))
    entries = []
    for n, (team, roles) in enumerate(teams):
        other = teams[1 - n][1]
        for role in ROLES:
            p = roles[role]
            items = []
            for item in (p.get("inventory") or {}).get("items") or []:
                if item.get("name") and (item.get("equipped") or 0) > 0 and item["name"] not in items:
                    items.append(item["name"])
            timeline = sorted(events.get((gid, p.get("id")), []), key=lambda e: e[0])
            entries.append({
                "series_id": row["series_id"],
                "game_id": gid,
                "date": at.strftime("%Y-%m-%d"),
                "started_ms": int(at.timestamp() * 1000),
                "league": league,
                "patch": short_patch((game.get("titleVersion") or {}).get("name"), row.get("patch")),
                "length_secs": int((game.get("clock") or {}).get("currentSeconds") or 0),
                "player": p.get("name") or "",
                "team": team.get("name") or "",
                "champion": ((p.get("character") or {}).get("name") or "").strip(),
                "role": role,
                "win": bool(team.get("won")),
                "opponent": ((other[role].get("character") or {}).get("name") or "").strip(),
                "kills": int(p.get("kills") or 0),
                "deaths": int(p.get("deaths") or 0),
                "assists": int(p.get("killAssistsGiven") or 0),
                "items": items,
                "events": timeline,
            })
    return entries


def main(argv: list[str] | None = None) -> int:
    sys.stdout.reconfigure(errors="replace")
    sys.stderr.reconfigure(errors="replace")
    ap = argparse.ArgumentParser(
        description="Aggregate the GRID LoL snapshot into Draftly's pro (Competitive / All) data."
    )
    ap.add_argument(
        "--data-dir",
        help="GRID snapshot directory ($STL_DATA_DIR, else ../stl-hackathon-2026-grid-starter next to the repo)",
    )
    ap.add_argument("--out", help="output file (default %%LOCALAPPDATA%%\\league-analysis\\pro\\competitive.json)")
    ap.add_argument("--builds-out", help="builds output file (default builds.json next to the --out file)")
    ap.add_argument(
        "--half-life",
        type=float,
        default=DEFAULT_HALF_LIFE,
        metavar="DAYS",
        help="recency half-life: a game this many days older than the newest counts half as much "
        "(default %(default)s; every valid game is used, there is no hard cutoff)",
    )
    args = ap.parse_args(argv)
    if args.half_life <= 0:
        ap.error("--half-life must be positive")

    data_dir = Path(args.data_dir or default_data_dir())
    games_csv = data_dir / "meta" / "games.csv"
    if not games_csv.is_file():
        print(f"error: {games_csv} not found; pass --data-dir pointing at the GRID snapshot", file=sys.stderr)
        return 2

    games = valid_games(games_csv.parent)
    if not games:
        print(f"error: no valid games in {games_csv}", file=sys.stderr)
        return 1
    newest = max(at for at, _ in games)

    by_series = defaultdict(list)
    for at, row in games:
        by_series[row["series_id"]].append((at, row))

    dropped = Counter()
    weighted = []  # per kept game: ((team A, team B), recency weight)
    drafted = []  # per kept game with a usable draft: (picks in order, winning side, recency weight)
    draft_skipped = Counter()
    used = []  # start times of kept games
    build_rows = []  # per kept game: (final game, games.csv row, start, series id)
    build_events = {}  # series id -> {(game id, player id): [[second, action, item]]}
    build_drops = Counter()
    samples_by_series = {}
    for sid in sorted(by_series, key=int):
        feed = data_dir / "lol" / f"events_{sid}_grid.jsonl.zst"
        if not feed.is_file():
            dropped["feed missing"] += len(by_series[sid])
            continue
        state, samples = read_feed(feed)
        samples_by_series[sid] = samples
        final = {g.get("id"): g for g in ((state or {}).get("games") or [])}
        series_kept = False
        for at, row in by_series[sid]:
            game = final.get(row["game_id"])
            result = game_sides(game, row["game_id"], samples)
            if isinstance(result, str):
                dropped[result] += 1
            else:
                weight = recency_weight(at, newest, args.half_life)
                weighted.append((result, weight))
                used.append(at)
                build_rows.append((game, row, at))
                series_kept = True
                picks = draft_order(game, result)
                if isinstance(picks, str):
                    draft_skipped[picks] += 1
                else:
                    drafted.append((picks, 0 if result[0][1] else 1, weight))
        if series_kept:
            build_events[sid], drops = read_builds(feed)
            build_drops.update(drops)

    leagues = Counter()
    names = {}
    series_csv = data_dir / "lol" / "series.csv"
    if series_csv.is_file():
        with open(series_csv, encoding="utf-8", newline="") as fh:
            names = {row["series_id"]: row["event"] for row in csv.DictReader(fh)}
        for sid, rows in by_series.items():
            leagues[names.get(sid, f"series {sid}")] += len(rows)

    print(f"Snapshot: {data_dir}")
    print(f"Valid games: {len(games)}, newest {newest:%Y-%m-%d}, recency half-life {args.half_life:g} days")
    if leagues:
        print("Leagues: " + ", ".join(f"{name} ({n} games)" for name, n in leagues.most_common()))
    kept = len(weighted)
    drop_text = ", ".join(f"{reason} {n}" for reason, n in dropped.most_common()) or "none"
    print(f"Series: {len(by_series)}, games: {kept} kept, {sum(dropped.values())} dropped ({drop_text})")
    if not kept:
        print("error: no usable games; nothing written", file=sys.stderr)
        return 1
    first, last = min(used), max(used)
    effective = sum(weight for _, weight in weighted)
    print(f"Dates used: {first:%Y-%m-%d} to {last:%Y-%m-%d}, effective games {effective:.1f}")

    skip_text = ", ".join(f"{reason} {n}" for reason, n in draft_skipped.most_common()) or "none"
    print(f"Draft data: {len(drafted)} of {kept} kept games, skipped {sum(draft_skipped.values())} ({skip_text})")
    doc = build_document(weighted, len(by_series), first, last, args.half_life, drafted)
    out = Path(args.out or default_out())
    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = out.with_name(out.name + ".tmp")
    tmp.write_text(json.dumps(doc, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    os.replace(tmp, out)
    print(f"Wrote {out} ({out.stat().st_size / 1024:.1f} KB)")

    entries = []
    for game, row, at in sorted(build_rows, key=lambda r: r[2], reverse=True):
        entries += build_entries(
            game, row, at, names.get(row["series_id"], ""), build_events[row["series_id"]],
            samples_by_series[row["series_id"]],
        )
    kept_events = sum(len(e["events"]) for e in entries)
    drop_text = ", ".join(f"{reason} {n}" for reason, n in build_drops.most_common()) or "none"
    builds = {
        "schema": SCHEMA,
        "generated": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "games": entries,
    }
    builds_out = Path(args.builds_out or (out.with_name("builds.json") if args.out else default_out().with_name("builds.json")))
    builds_out.parent.mkdir(parents=True, exist_ok=True)
    tmp = builds_out.with_name(builds_out.name + ".tmp")
    tmp.write_text(json.dumps(builds, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    os.replace(tmp, builds_out)
    print(
        f"Builds: {len(build_rows)} games, {len(entries)} players, {kept_events} item events kept, "
        f"dropped ({drop_text})"
    )
    print(f"Wrote {builds_out} ({builds_out.stat().st_size / 1024:.1f} KB)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
