#!/usr/bin/env python3
"""Запуск тестов по уровням. Правило описано в AGENTS.md.

  python tools/tests.py                    доработка: тесты только изменённых модулей
  python tools/tests.py имя [имя ...]      доработка: только названные тесты или модули
  python tools/tests.py --affected         архитектура: ещё и модули, которые используют изменённые
  python tools/tests.py --regress          перед релизом, локально
  python tools/tests.py --failed           после правки: то, что упало в регрессе, и тесты изменённых файлов
  python tools/tests.py --full             всё; только по прямому запросу

  --base main   считать изменённым всё после общего предка с веткой (иначе: незакоммиченное,
                а если его нет, последний коммит)
  --show        показать команды и ничего не запускать
"""
import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PY = [sys.executable, "-B"]
# Что осталось непройденным после --regress: коммит и команды с именами упавших тестов.
STATE = ROOT / "target" / "regress.json"
WINDOW_CRATES = {"versekit-ui", "versekit-overlay"}


def git(*args):
    out = subprocess.run(["git", "-c", "core.quotepath=off", *args], cwd=ROOT, check=True,
                         capture_output=True, encoding="utf-8")
    return [line for line in out.stdout.splitlines() if line]


def changed(base):
    if base:
        files = git("diff", "--name-only", "--merge-base", base)
    else:
        files = git("diff", "--name-only", "HEAD")
    files += git("ls-files", "--others", "--exclude-standard")
    if not files and not base:
        files = git("diff", "--name-only", "HEAD~1", "HEAD")
    return sorted(set(files))


def module(path):
    """(крейт, фильтры тестов) для файла в crates/*/src, иначе None."""
    m = re.fullmatch(r"crates/([^/]+)/src/(.+)\.(rs|wgsl)", path)
    if not m or not (ROOT / path).exists():
        return None
    crate, name = m[1], m[2]
    source = ROOT / "crates" / crate / "src"
    if name in ("lib", "main"):
        # Фильтр ищет подстроку, поэтому `tests::` захватил бы весь крейт: тесты корня называем по именам.
        text = (ROOT / path).read_text(encoding="utf-8")
        return crate, {f"tests::{test}" for test in re.findall(r"#\[test\]\s+(?:#\[[^\]]*\]\s+)*fn (\w+)", text)}
    if name.endswith("/mod"):
        name = name[:-4]
    # У модуля с подмодулями берём только его собственные тесты.
    own = "::tests::" if (source / name).is_dir() else "::"
    return crate, {name.replace("/", "::") + own}


def users(paths):
    """Файлы, которые называют изменённые модули через `имя::` или `use …имя`.

    В чужом крейте имя считается, только если файл обращается к крейту изменённого модуля."""
    names = {}
    for p in paths:
        if (found := module(p)) and Path(p).stem not in ("lib", "main", "mod"):
            names.setdefault(found[0], set()).add(re.escape(Path(p).stem))
    patterns = {crate: re.compile(rf"\b(?:{'|'.join(sorted(n))})::|\buse\s[^;]*\b(?:{'|'.join(sorted(n))})\b")
                for crate, n in names.items()}
    result = []
    for f in git("ls-files", "crates/*/src/*.rs"):
        if f in paths or not (ROOT / f).exists():
            continue
        text = (ROOT / f).read_text(encoding="utf-8")
        for crate, pattern in patterns.items():
            near = f.startswith(f"crates/{crate}/") or crate.replace("-", "_") in text
            if near and pattern.search(text):
                result.append(f)
                break
    return result


def by_name(crate, names):
    source = ROOT / "crates" / crate / "src"
    kind = ["--lib"] if (source / "lib.rs").exists() else []
    if (source / "main.rs").exists():
        kind.append("--bins")
    return ["cargo", "test", "--locked", "-p", crate, *kind, "--", *names]


def for_files(files):
    commands, filters, targets = [], {}, {}
    for path in files:
        if found := module(path):
            if found[1]:
                filters.setdefault(found[0], set()).update(found[1])
        elif m := re.fullmatch(r"crates/([^/]+)/(tests|examples)/([^/]+)\.rs", path):
            targets.setdefault((m[1], m[2]), set()).add(m[3])
        elif path.startswith("crates/versekit-core/lang/"):
            targets.setdefault(("versekit-core", "tests"), set()).add("language_files")
            check = [*PY, "tools/sprachen_pruefen.py"]
            if check not in commands:
                commands.append(check)
    for crate, names in sorted(filters.items()):
        commands.append(by_name(crate, sorted(names)))
    for (crate, kind), names in sorted(targets.items()):
        verb, flag = ("test", "--test") if kind == "tests" else ("check", "--example")
        commands.append(["cargo", verb, "--locked", "-p", crate, *(x for n in sorted(names) for x in (flag, n))])
    return commands


def regress():
    """Локальный регресс: тот же набор, что запускает full_tests в release.yml."""
    return [
        ["cargo", "fmt", "--all", "--", "--check"],
        [*PY, "tools/privacy_scan.py"],
        [*PY, "tools/sprachen_pruefen.py"],
        ["cargo", "clippy", "--release", "--workspace", "--locked", "--", "-D", "warnings"],
        ["cargo", "test", "--locked", "--no-fail-fast", "-p", "versekit-core", "-p", "versekit-app",
         "-p", "versekit-orgserver", "-p", "versekit-streamdeck", "-p", "versekit-touchportal"],
        ["cargo", "test", "--locked", "--no-fail-fast", "-p", "versekit-gamedata", "--test", "no_key"],
        ["cargo", "test", "--locked", "--no-fail-fast", "--workspace", "--test", "standards"],
        ["cargo", "test", "--locked", "--no-fail-fast", "-p", "versekit-ui", "-p", "versekit-overlay", "--lib", "--",
         "--skip", "a_game_not_found_shows_where_it_was_looked_for",
         "--skip", "real_data_show_the_game_folder_that_is_there_and_say_when_it_is_not"],
        ["cargo", "test", "--locked", "--no-fail-fast", "-p", "versekit-ui", "--test", "org_connect",
         "--test", "layout_guard"],
    ]


def run(command, env):
    """Выполняет команду, показывает её вывод и возвращает код и имена упавших тестов."""
    names = set()
    with subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE, encoding="utf-8",
                          errors="replace") as process:
        for line in process.stdout:
            print(line, end="", flush=True)
            if m := re.match(r"test (\S+)(?: - should panic)? \.\.\. FAILED", line):
                names.add(m[1])
    return process.returncode, sorted(names)


def only(command, names):
    """Та же команда только для названных тестов; без имён (не собралось, clippy) вся команда."""
    if not names:
        return command
    return [*command, *([] if "--" in command else ["--"]), "--exact", *names]


def main():
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("names", nargs="*", metavar="имя")
    level = p.add_mutually_exclusive_group()
    level.add_argument("--affected", action="store_true")
    level.add_argument("--regress", action="store_true")
    level.add_argument("--failed", action="store_true")
    level.add_argument("--full", action="store_true")
    p.add_argument("-p", "--package", default="versekit-ui", help="крейт для названных тестов")
    p.add_argument("--base")
    p.add_argument("--show", action="store_true")
    args = p.parse_args()
    if args.names and (args.affected or args.regress or args.failed or args.full):
        p.error("имена тестов указываются только для доработки")

    env = dict(os.environ)
    kept = args.regress or args.failed
    if kept:
        env.update(VERSEKIT_NO_NET="1", VERSEKIT_TESTUMGEBUNG="hobokit-checks")
    if args.full:
        commands = [["cargo", "test", "--locked", "--workspace", "--no-fail-fast"]]
    elif args.regress:
        commands = regress()
    elif args.failed:
        if not STATE.exists():
            p.error("сначала нужен --regress")
        state = json.loads(STATE.read_text(encoding="utf-8"))
        again = [only(item["command"], item["names"]) for item in state["failed"]]
        commands = again + [c for c in for_files(changed(state["commit"])) if c not in again]
    elif args.names:
        commands = [by_name(args.package, args.names)]
    else:
        files = changed(args.base)
        if args.affected:
            files += users(files)
        commands = for_files(files)
    if not commands:
        print("Изменений, для которых есть тесты, нет.")
        return 0

    failed, left = [], []
    for command in commands:
        line = subprocess.list2cmdline(command)
        print(f"> {line}", flush=True)
        if args.show:
            continue
        # На Linux без экрана тестам окна нужен виртуальный.
        window = any(c in command for c in WINDOW_CRATES | {"--workspace"}) and command[1] == "test"
        if sys.platform == "linux" and window and not (env.get("DISPLAY") or env.get("WAYLAND_DISPLAY")):
            command = ["xvfb-run", "-a", *command]
        code, names = run(command, env)
        if code:
            failed.append(line)
            # Без --no-fail-fast cargo останавливается на первом упавшем наборе: остальные ещё не проверены.
            whole = "--no-fail-fast" in command or "--exact" in command
            source = command[2:] if command[0] == "xvfb-run" else command
            if "--exact" in source and names:
                source = source[:source.index("--exact")]
            left.append({"command": source, "names": names if whole else []})
    if kept and not args.show:
        STATE.parent.mkdir(exist_ok=True)
        STATE.write_text(json.dumps({"commit": git("rev-parse", "HEAD")[0], "failed": left}, ensure_ascii=False,
                                    indent=1), encoding="utf-8")
    if failed:
        print("\nНе прошли:\n  " + "\n  ".join(failed))
    elif not args.show:
        print("\nВсё прошло.")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
