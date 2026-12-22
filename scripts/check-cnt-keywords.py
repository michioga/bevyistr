"""Compare FrontISTR's CNT card registrations with the embedded database.

Usage (Python 3.11+): python scripts/check-cnt-keywords.py ../FrontISTR
Reports registry coverage only. A registered card may still be blocked.
"""

import argparse
from pathlib import Path
import re
import tomllib


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frontistr", type=Path, help="FrontISTR source root")
    args = parser.parse_args()
    source = args.frontistr / "fistr1/src/common/fstr_setup.f90"
    registry = Path(__file__).resolve().parents[1] / "hecmw/src/keywords.toml"
    cnt = tomllib.loads(registry.read_text(encoding="utf-8"))["cnt"]
    text = source.read_text(encoding="utf-8")
    text = re.sub(r"(?m)!.*$", "", text)
    text = re.sub(r"&\s*\n\s*&?", "", text)
    calls = re.findall(r"(?im)^\s*call\s+fstr_card_add\s*\((.*)", text)
    if not calls:
        parser.error(f"No CNT registrations found in {source}")
    names = set()
    for call in calls:
        name = re.match(r"""[^,]+,\s*['"]([^'"]+)['"]""", call)
        if not name:
            parser.error(f"Unrecognized fstr_card_add arguments: {call}")
        names.add(name[1].strip().upper())

    remaining = names.copy()
    for category in ("parameters", "special", "blocked"):
        keys = set(cnt[category])
        print(f"{category}: {len(names & keys)} in solver, {len(keys)} in registry")
        remaining -= keys
    extra = set().union(*cnt.values()) - names
    print("Registry only (including aliases and terminators):", *sorted(extra))
    if remaining:
        print("Missing from registry:", *sorted(remaining))
        return 1
    print(f"All {len(names)} solver registrations classified.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
