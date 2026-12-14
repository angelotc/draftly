#!/usr/bin/env python3
"""Generate or audit data/champion_traits.json for Draftly team-comp analysis.

Seeds base ratings/subclasses from Data Dragon + Meraki/CommunityDragon, applies
curated kit-level overrides (waveclear, depush, poke, splitpush, engage, disengage,
dive, backline_access, peel, zero-CC adjustments, shapeshifter range), and writes
data/champion_traits.json sorted by normalized ddragon_id.

Usage:
  python scripts/sync_champion_traits.py            # regenerate data/champion_traits.json
  python scripts/sync_champion_traits.py --check    # verify all DDragon champs exist
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT_PATH = ROOT / "data" / "champion_traits.json"
MERAKI_URL = "https://cdn.merakianalytics.com/riot/lol/resources/latest/en-US/champions.json"
DDRAGON_VERSIONS = "https://ddragon.leagueoflegends.com/api/versions.json"
CDRAGON_CHAMP = "https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1/champions/{cid}.json"


def norm(s: str) -> str:
    return re.sub(r"[^a-z0-9]", "", s.lower())


def fetch_json(url: str):
    req = urllib.request.Request(url, headers={"User-Agent": "Draftly-TraitSync/1.0"})
    with urllib.request.urlopen(req, timeout=20) as r:
        return json.loads(r.read().decode("utf-8"))


def load_ddragon() -> dict:
    cache = Path(os.environ.get("LOCALAPPDATA", "")) / "league-analysis" / "cache"
    if cache.is_dir():
        files = sorted(
            f for f in glob.glob(str(cache / "ddragon_*.json"))
            if os.path.basename(f).count("_") == 1
        )
        if files:
            return json.loads(Path(files[-1]).read_text(encoding="utf-8"))["data"]
    ver = fetch_json(DDRAGON_VERSIONS)[0]
    return fetch_json(f"https://ddragon.leagueoflegends.com/cdn/{ver}/data/en_US/champion.json")["data"]


# --- Curated trait sets (keyed by normalized ddragon_id) ---

# Shapeshifters & range exceptions vs Riot's static attackType
FORCE_RANGED = {"kayle", "gangplank", "yunara", "mel"}
FORCE_MELEE = {"elise", "nidalee", "jayce", "gnar", "samira", "locke", "zaahen"}

# Riot's playstyleInfo.crowdControl floors at 1; explicit 0/1/2 overrides
CC_OVERRIDE: dict[str, int] = {
    "akshan": 0, "ezreal": 0, "kaisa": 0, "katarina": 0, "khazix": 0,
    "lucian": 0, "masteryi": 0, "nidalee": 0, "samira": 0, "sivir": 0,
    "yunara": 0,
    "kindred": 1, "leblanc": 1, "nasus": 1, "olaf": 1, "quinn": 1,
    "rengar": 1, "rumble": 1, "senna": 1, "soraka": 1, "zeri": 1,
    "locke": 1,
    "gnar": 2, "zaahen": 2,
}

# Peel rating (0..3). Remember melee+engage champions have one engager subtracted at team level.
PEEL_3 = {
    # Enchanters & dedicated protectors
    "bard", "ivern", "janna", "karma", "kayle", "lulu", "milio", "morgana",
    "nami", "senna", "seraphine", "sona", "soraka", "taric", "thresh",
    "yuumi", "zilean",
    # Wardens & peel tanks (melee+engage -> contribute when paired with another engager)
    "alistar", "braum", "rakan", "shen", "tahmkench",
}

PEEL_2 = {
    # Zone / disengage / anti-dive carries & mages
    "aatrox", "anivia", "annie", "ashe", "cassiopeia", "fiddlesticks", "fiora",
    "hwei", "jayce", "kindred", "lissandra", "lux", "malzahar", "mordekaiser",
    "neeko", "nilah", "orianna", "renata", "sivir", "taliyah", "trundle",
    "twistedfate", "urgot", "varus", "veigar", "xerath", "yorick", "ziggs", "zyra",
    # CC-heavy tanks & bruisers
    "amumu", "blitzcrank", "chogath", "galio", "gragas", "jarvaniv", "kled",
    "ksante", "leesin", "leona", "lillia", "maokai", "nautilus", "nunu",
    "ornn", "poppy", "pyke", "rammus", "rell", "sejuani", "sion", "vi",
    "viego", "volibear", "warwick", "xinzhao", "yasuo", "zac",
}

PEEL_0 = {
    "akshan", "ezreal", "kaisa", "katarina", "khazix", "locke",
    "lucian", "masteryi", "naafiri", "yunara", "zaahen", "zeri",
}

FRONTLINE_EXTRA = {
    "gnar", "hecarim", "jarvaniv", "kled", "olaf", "rakan", "reksai",
    "renekton", "thresh", "vi", "warwick", "monkeyking", "xinzhao", "zaahen",
    "singed", "chogath", "swain", "gragas",
}
FRONTLINE_EXCLUDE = {"blitzcrank", "fiora", "jax", "gwen", "camille", "ambessa", "irelia", "riven"}

ENGAGE = {
    "alistar", "amumu", "anivia", "annie", "ashe", "aurora", "azir", "bard",
    "blitzcrank", "braum", "camille", "chogath", "corki", "diana", "ekko",
    "elise", "evelynn", "fiddlesticks", "fizz", "galio", "gangplank", "gnar",
    "gragas", "hecarim", "hwei", "ivern", "jarvaniv", "jax", "kalista", "kayn",
    "kennen", "kled", "ksante", "leblanc", "leesin", "leona", "lillia",
    "lissandra", "malphite", "maokai", "mel", "monkeyking", "morgana", "nami",
    "nautilus", "neeko", "nocturne", "nunu", "orianna", "ornn", "pantheon",
    "poppy", "pyke", "rakan", "rammus", "reksai", "rell", "renata", "rumble",
    "sejuani", "seraphine", "sett", "shen", "shyvana", "sion", "sivir",
    "skarner", "sona", "sylas", "tahmkench", "thresh", "twistedfate", "udyr",
    "varus", "vex", "vi", "viego", "volibear", "warwick", "xinzhao", "yasuo",
    "yone", "zac", "zyra",
}

DISENGAGE = {
    "alistar", "amumu", "anivia", "aurora", "azir", "bard", "braum", "briar",
    "cassiopeia", "corki", "galio", "gangplank", "gnar", "gragas", "heimerdinger",
    "hwei", "ivern", "janna", "kayle", "kindred", "leesin", "lissandra", "lulu",
    "lux", "maokai", "milio", "morgana", "nami", "neeko", "orianna", "poppy",
    "renata", "rumble", "ryze", "seraphine", "sett", "singed", "sona", "syndra",
    "tahmkench", "taliyah", "taric", "thresh", "tristana", "trundle", "veigar",
    "velkoz", "vex", "viktor", "xayah", "yasuo", "yorick", "ziggs", "zilean", "zyra",
}

DIVE = {
    "aatrox", "akali", "alistar", "ambessa", "amumu", "belveth", "braum", "briar",
    "camille", "diana", "ekko", "elise", "evelynn", "fiddlesticks", "fizz",
    "galio", "gnar", "gragas", "gwen", "hecarim", "irelia", "jarvaniv", "jax",
    "kaisa", "kassadin", "katarina", "kayn", "kennen", "khazix", "kled",
    "ksante", "leblanc", "leesin", "leona", "lissandra", "locke", "malphite",
    "maokai", "masteryi", "monkeyking", "naafiri", "nautilus", "nidalee",
    "nilah", "nocturne", "olaf", "ornn", "pantheon", "poppy", "pyke", "qiyana",
    "quinn", "rakan", "rammus", "reksai", "rell", "renekton", "rengar", "riven",
    "samira", "sejuani", "sett", "shaco", "shen", "shyvana", "sion", "skarner",
    "sylas", "talon", "tristana", "tryndamere", "vi", "viego", "volibear",
    "warwick", "xinzhao", "yasuo", "yone", "zaahen", "zac", "zed", "zilean",
}

BACKLINE_ACCESS = {
    "ahri", "akali", "akshan", "ambessa", "aurora", "azir", "belveth", "briar",
    "caitlyn", "camille", "corki", "diana", "ekko", "elise", "evelynn", "ezreal",
    "fiddlesticks", "fizz", "galio", "gangplank", "gnar", "gragas", "hecarim",
    "hwei", "irelia", "jarvaniv", "jax", "jayce", "jhin", "jinx", "kaisa",
    "karthus", "kassadin", "katarina", "kayn", "kennen", "khazix", "kled",
    "kogmaw", "leblanc", "leesin", "leona", "lillia", "lissandra", "locke",
    "lux", "malphite", "maokai", "mel", "missfortune", "monkeyking", "naafiri",
    "nautilus", "neeko", "nidalee", "nocturne", "orianna", "ornn", "pantheon",
    "pyke", "qiyana", "quinn", "rakan", "rammus", "reksai", "rell", "renekton",
    "rengar", "riven", "rumble", "sejuani", "shaco", "shyvana", "sion", "skarner",
    "smolder", "sylas", "syndra", "taliyah", "talon", "tristana", "twistedfate",
    "twitch", "varus", "velkoz", "vex", "vi", "viego", "viktor", "volibear",
    "warwick", "xerath", "xinzhao", "yasuo", "yone", "zaahen", "zac", "zed",
    "zeri", "ziggs", "zoe",
}

WAVECLEAR = {
    "aatrox", "ahri", "anivia", "annie", "aphelios", "aurelionsol", "aurora",
    "azir", "brand", "caitlyn", "cassiopeia", "chogath", "corki", "darius",
    "diana", "ekko", "gangplank", "garen", "gnar", "gragas", "graves", "gwen",
    "heimerdinger", "hwei", "illaoi", "irelia", "jayce", "jhin", "jinx", "kaisa",
    "karma", "karthus", "kassadin", "katarina", "kayle", "kennen", "kogmaw",
    "leblanc", "lissandra", "lucian", "lux", "malzahar", "masteryi", "mel",
    "missfortune", "mordekaiser", "morgana", "naafiri", "neeko", "nilah",
    "orianna", "ornn", "qiyana", "renata", "renekton", "riven", "rumble",
    "ryze", "samira", "seraphine", "sett", "shyvana", "singed", "sion", "sivir",
    "smolder", "swain", "sylas", "syndra", "taliyah", "talon", "teemo",
    "tristana", "tryndamere", "twistedfate", "urgot", "varus", "veigar",
    "velkoz", "vex", "viktor", "vladimir", "volibear", "xayah", "xerath",
    "yasuo", "yone", "yorick", "yunara", "zed", "zeri", "ziggs", "zilean",
    "zoe", "zyra",
}

DEPUSH = {
    "anivia", "aphelios", "aurelionsol", "azir", "brand", "caitlyn", "cassiopeia",
    "corki", "ezreal", "gangplank", "heimerdinger", "hwei", "jhin", "jinx",
    "karma", "karthus", "kayle", "kogmaw", "lissandra", "lux", "malzahar", "mel",
    "missfortune", "morgana", "neeko", "orianna", "rumble", "ryze", "seraphine",
    "sivir", "smolder", "syndra", "taliyah", "teemo", "tristana", "twistedfate",
    "varus", "veigar", "velkoz", "vex", "viktor", "vladimir", "xayah", "xerath",
    "ziggs", "zilean", "zyra",
}

POKE = {
    "ahri", "akshan", "aphelios", "ashe", "aurelionsol", "aurora", "azir",
    "brand", "caitlyn", "cassiopeia", "corki", "diana", "drmundo", "ekko",
    "elise", "ezreal", "gangplank", "gnar", "gragas", "heimerdinger", "hwei",
    "janna", "jayce", "jhin", "jinx", "kaisa", "karma", "karthus", "kayle",
    "kogmaw", "lillia", "lucian", "lulu", "lux", "malzahar", "maokai", "mel",
    "missfortune", "morgana", "nami", "nidalee", "orianna", "reksai", "rumble",
    "senna", "seraphine", "sivir", "smolder", "sona", "syndra", "taliyah",
    "teemo", "twistedfate", "varus", "veigar", "velkoz", "vex", "viktor",
    "xayah", "xerath", "yasuo", "yuumi", "zed", "ziggs", "zoe", "zyra",
}

SPLITPUSH = {
    "aatrox", "akali", "ambessa", "aurora", "belveth", "briar", "camille",
    "corki", "darius", "fiora", "gangplank", "garen", "gnar", "gwen", "illaoi",
    "irelia", "jax", "jayce", "jinx", "kayle", "masteryi", "mordekaiser",
    "nasus", "pantheon", "quinn", "renekton", "riven", "ryze", "shaco", "shen",
    "shyvana", "singed", "sion", "talon", "tristana", "trundle", "tryndamere",
    "twistedfate", "udyr", "monkeyking", "yorick", "zed",
}


def build_traits(dd: dict, meraki_by_id: dict) -> dict[str, dict]:
    out: dict[str, dict] = {}
    for v in sorted(dd.values(), key=lambda x: norm(x["id"])):
        key = norm(v["id"])
        cid = int(v["key"])
        m = meraki_by_id.get(cid)

        if m is not None:
            roles = set(m.get("roles", []))
            ratings = m.get("attributeRatings", {})
            raw_ranged = m.get("attackType") == "RANGED"
            raw_cc = int(ratings.get("control", 1))
            raw_fl = bool(roles & {"TANK", "JUGGERNAUT", "VANGUARD", "WARDEN"})
        else:
            # Fallback to CommunityDragon for newest releases absent from Meraki
            cd = fetch_json(CDRAGON_CHAMP.format(cid=cid))
            roles = {r.upper() for r in cd.get("roles", [])}
            pi = cd.get("playstyleInfo", {})
            ti = cd.get("tacticalInfo", {})
            raw_ranged = ti.get("attackType") == "ranged"
            raw_cc = int(pi.get("crowdControl", 1))
            raw_fl = "TANK" in roles or int(pi.get("durability", 1)) >= 3

        ranged = True if key in FORCE_RANGED else (False if key in FORCE_MELEE else raw_ranged)
        cc = CC_OVERRIDE.get(key, raw_cc)
        cc = max(0, min(3, cc))
        frontline = (raw_fl or key in FRONTLINE_EXTRA) and key not in FRONTLINE_EXCLUDE

        if key in PEEL_3:
            peel = 3
        elif key in PEEL_2:
            peel = 2
        elif key in PEEL_0:
            peel = 0
        else:
            peel = 1

        out[key] = {
            "ranged": ranged,
            "frontline": frontline,
            "engage": key in ENGAGE,
            "disengage": key in DISENGAGE,
            "dive": key in DIVE,
            "backline_access": key in BACKLINE_ACCESS,
            "waveclear": key in WAVECLEAR,
            "depush": key in DEPUSH,
            "poke": key in POKE,
            "splitpush": key in SPLITPUSH,
            "cc": cc,
            "peel": peel,
        }
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true", help="check data/champion_traits.json covers every DDragon champion")
    args = ap.parse_args()

    dd = load_ddragon()
    if args.check:
        existing = json.loads(OUT_PATH.read_text(encoding="utf-8"))
        missing = sorted(norm(v["id"]) for v in dd.values() if norm(v["id"]) not in existing)
        if missing:
            print(f"Missing {len(missing)} champions in {OUT_PATH}: {', '.join(missing)}", file=sys.stderr)
            return 1
        print(f"OK: {len(existing)} traits cover all {len(dd)} Data Dragon champions.")
        return 0

    meraki = fetch_json(MERAKI_URL)
    meraki_by_id = {v["id"]: v for v in meraki.values()}
    traits = build_traits(dd, meraki_by_id)
    OUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    OUT_PATH.write_text(json.dumps(traits, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {len(traits)} champion trait records to {OUT_PATH}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
