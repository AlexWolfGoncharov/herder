#!/usr/bin/env python3
"""Checks docs/screens.toml against the `// screen: <id>` tags in apple/ and linux/.

    scripts/screens.py           what the `ci` workflow runs: the file and the tags agree
    scripts/screens.py --todos   also asks Basecamp (the `basecamp` CLI, logged in) whether
                                 each `todo` is still open; run it locally, CI has no login

AGENTS.md ("Apps") says why the apps keep this list.
"""

import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCREENS = "docs/screens.toml"
BASECAMP_PROJECT = "49114742"

TAG = re.compile(r"^\s*//\s*screen:\s*(\S+)\s*$")
ID = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
TODO = re.compile(r"^P\d+\.\d+$")
DECLARATION = re.compile(r"\b(?:struct|class|enum|fn|func|impl)\s+([A-Za-z_][A-Za-z0-9_]*)")
# Lines that may sit between a tag and the item it tags.
BETWEEN = re.compile(r"^\s*(//|#\[|#if|@|$)")


def tags(top: str, suffix: str):
    """Each tag under `top` as (id, file, line, the item it tags or None)."""
    found = []
    for path in sorted((ROOT / top).rglob(f"*{suffix}")):
        if "target" in path.relative_to(ROOT).parts:
            continue
        lines = path.read_text(encoding="utf-8").splitlines()
        for i, line in enumerate(lines):
            match = TAG.match(line)
            if not match:
                continue
            item = None
            for after in lines[i + 1 :]:
                if BETWEEN.match(after):
                    continue
                declared = DECLARATION.search(after)
                item = declared.group(1) if declared else None
                break
            found.append((match.group(1), path.relative_to(ROOT).as_posix(), i + 1, item))
    return found


def check() -> tuple[list[str], dict]:
    errors = []
    try:
        screens = tomllib.loads((ROOT / SCREENS).read_text(encoding="utf-8")).get("screen", [])
    except tomllib.TOMLDecodeError as error:
        return [f"{SCREENS}: not valid TOML: {error}"], {}

    entries = {}
    for entry in screens:
        sid = entry.get("id")
        where = f"{SCREENS}: screen {sid!r}"
        if not isinstance(sid, str) or not ID.match(sid):
            errors.append(f"{where}: `id` must be lowercase words joined by `-`, like \"hub-page\".")
            continue
        if sid in entries:
            errors.append(f"{where}: the id is used twice; give each screen its own.")
            continue
        entries[sid] = entry
        if not isinstance(entry.get("name"), str):
            errors.append(f"{where}: add `name`, what people call the screen.")
        if not isinstance(entry.get("apple"), str):
            errors.append(f"{where}: add `apple`, the Swift view type tagged `// screen: {sid}`.")
        linux = entry.get("linux")
        if isinstance(linux, str):
            if not re.match(r"^linux/.+\.rs:[A-Za-z_][A-Za-z0-9_]*$", linux):
                errors.append(f"{where}: `linux` must be \"linux/src/<file>.rs:<fn or type>\", not {linux!r}.")
        elif isinstance(linux, dict) and set(linux) == {"todo"}:
            if not TODO.match(str(linux["todo"])):
                errors.append(f"{where}: `todo` must be a Basecamp todo code like \"P26.40\", not {linux['todo']!r}.")
        elif isinstance(linux, dict) and set(linux) == {"na"}:
            if not str(linux["na"]).strip():
                errors.append(f"{where}: `na` must say why the screen has no place on Linux.")
        else:
            errors.append(
                f"{where}: `linux` must be \"linux/src/<file>.rs:<item>\", {{ todo = \"P<n>.<m>\" }} "
                "or { na = \"<why>\" }."
            )

    tagged = {}
    for sid, file, line, item in tags("apple", ".swift"):
        where = f"{file}:{line}: `// screen: {sid}`"
        if sid not in entries:
            errors.append(f"{where} names no screen in {SCREENS}. Add a [[screen]] with id = \"{sid}\", or fix the id.")
            continue
        if sid in tagged:
            errors.append(f"{where} is also on {tagged[sid]}. Tag only the view type named by `apple`.")
            continue
        tagged[sid] = f"{file}:{line}"
        apple = entries[sid].get("apple")
        if item != apple:
            errors.append(
                f"{where} sits above {item or 'no type'}, but {SCREENS} says apple = \"{apple}\". "
                "Move the tag to the line above that type, or fix `apple`."
            )
    for sid, entry in entries.items():
        if sid not in tagged and isinstance(entry.get("apple"), str):
            errors.append(
                f"{SCREENS}: screen \"{sid}\" has no tag in apple/. "
                f"Add `// screen: {sid}` on the line above `struct {entry['apple']}`."
            )

    linux_tags = tags("linux", ".rs")
    for sid, file, line, item in linux_tags:
        where = f"{file}:{line}: `// screen: {sid}`"
        if sid not in entries:
            errors.append(f"{where} names no screen in {SCREENS}. Add a [[screen]] with id = \"{sid}\", or fix the id.")
        elif isinstance(entries[sid].get("linux"), dict) and "na" in entries[sid]["linux"]:
            errors.append(f"{where}: {SCREENS} says the screen has no place on Linux (`na`). Set `linux` to this item, or drop the tag.")
        elif item is None:
            errors.append(f"{where} sits above no fn or type. Put it on the line above the item that builds the screen.")
    for sid, entry in entries.items():
        linux = entry.get("linux")
        if not isinstance(linux, str) or ":" not in linux:
            continue
        file, item = linux.rsplit(":", 1)
        if not (ROOT / file).is_file():
            errors.append(f"{SCREENS}: screen \"{sid}\" says linux = \"{linux}\", but {file} does not exist.")
        elif not any(t[0] == sid and t[1] == file and t[3] == item for t in linux_tags):
            errors.append(
                f"{SCREENS}: screen \"{sid}\" says linux = \"{linux}\", but {file} has no `// screen: {sid}` "
                f"above `{item}`. Add the tag there, or point `linux` at the item that builds it."
            )
    return errors, entries


def check_todos(entries: dict) -> list[str]:
    """Each `todo` code's Basecamp todo, open: once done, the screen names its Linux item."""
    codes = {}
    for sid, entry in entries.items():
        linux = entry.get("linux")
        if isinstance(linux, dict) and "todo" in linux:
            codes.setdefault(linux["todo"], []).append(sid)
    found = {}
    for status in ([], ["--completed"]):
        result = subprocess.run(
            ["basecamp", "todos", "list", "--in", BASECAMP_PROJECT, "--all", "--json", *status],
            capture_output=True, text=True,
        )
        if result.returncode != 0:
            return [f"basecamp todos list failed (is the basecamp CLI logged in?): {result.stderr.strip()}"]
        data = json.loads(result.stdout)
        for todo in data.get("data", data) if isinstance(data, dict) else data:
            code = todo["title"].split(" ", 1)[0]
            if code in codes:
                found[code] = todo
    errors = []
    for code, ids in sorted(codes.items()):
        todo = found.get(code)
        if todo is None:
            errors.append(f"{code}: no Basecamp todo has this code; create it, or fix the code on {', '.join(ids)}.")
        elif todo.get("completed"):
            errors.append(
                f"{code} is done in Basecamp ({todo['title']}), but {', '.join(ids)} {'still says' if len(ids) == 1 else 'still say'} todo. "
                "Set each to linux = \"linux/src/<file>.rs:<item>\" and tag that item."
            )
    return errors


def main() -> int:
    errors, entries = check()
    if "--todos" in sys.argv[1:] and not errors:
        errors = check_todos(entries)
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        print(f"\n{len(errors)} problem(s) with {SCREENS}; AGENTS.md (\"Apps\") says how it is kept.", file=sys.stderr)
        return 1
    level = sum(isinstance(e.get("linux"), str) for e in entries.values())
    todo = sum(isinstance(e.get("linux"), dict) and "todo" in e["linux"] for e in entries.values())
    print(f"{SCREENS}: {len(entries)} screens, {level} on Linux, {todo} to do.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
