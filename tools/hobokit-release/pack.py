"""Package the Windows release and its integration plugins."""

import json
from pathlib import Path
import re
import sys
from zipfile import ZIP_DEFLATED, ZipFile


def pack(tag, commit, bin_dir, destination):
    repo = Path(__file__).resolve().parents[2]
    revision = re.fullmatch(r"hobokit-(\d+\.\d+\.\d+)-(r[1-9]\d*)", tag)
    if not revision or not re.fullmatch(r"[a-f0-9]{40}", commit):
        raise ValueError("Invalid HoboKit tag or commit")
    slug = tag.removeprefix("hobokit-")
    notes = (repo / "hobokit" / "releases" / f"{slug}.md").read_text(encoding="utf-8")
    title = notes.splitlines()[0].removeprefix("# ")
    source = f"https://github.com/roadracer/VerseKit/tree/{commit}"
    bin_dir = Path(bin_dir)
    files = {
        "HoboKit.exe": bin_dir / "versekit.exe",
        "LICENSE.txt": repo / "LICENSE",
        "licenses/Lato-OFL.txt": repo / "crates/versekit-ui/fonts/OFL.txt",
        "licenses/Tektur-OFL.txt": repo / "crates/versekit-ui/fonts/Tektur-OFL.txt",
        "licenses/Exo2-OFL.txt": repo / "crates/versekit-ui/fonts/Exo2-OFL.txt",
        "licenses/StreamDeck.md": repo / "streamdeck-plugin/zip/LIZENZEN.md",
        "licenses/fleet.txt": repo / "daten/flottenanalyse-LICENSE.txt",
        "licenses/icons.txt": repo / "assets/symbole/LIZENZ.txt",
        "licenses/deck.md": repo / "assets/deck/LICENSE.md",
    }
    for path in sorted((repo / "crates/versekit-core/licenses").glob("*-LICENSE.txt")):
        files[f"licenses/{path.name}"] = path
    for name, plugin, manifest in (
        ("VerseKit.streamDeckPlugin", "streamdeck", "manifest.json"),
        ("VerseKit.tpp", "touchportal", "entry.tp"),
    ):
        path = repo / "target" / plugin / name
        with ZipFile(path) as archive:
            assert archive.testzip() is None, name
            metadata, = [file for file in archive.namelist() if file.endswith(f"/{manifest}")]
            json.loads(archive.read(metadata).decode("utf-8-sig"))
            executable, = [file for file in archive.namelist() if file.lower().endswith(".exe")]
            assert archive.read(executable) == (bin_dir / f"versekit-{plugin}.exe").read_bytes(), name
        files[name] = path
    for name in ("VerseKit-Icons.tpi", "VerseKit-Seiten-de.tpz2", "VerseKit-Seiten-en.tpz2"):
        files[name] = repo / "target/touchportal" / name
    with ZipFile(destination, "w", ZIP_DEFLATED, compresslevel=6) as archive:
        for name, path in files.items():
            assert path.is_file() and path.stat().st_size, name
            archive.write(path, f"HoboKit/{name}")
        readme = f"{title} · Hobo Security\n{source}\n\n{notes}"
        archive.writestr("HoboKit/README.txt", readme.encode("utf-8-sig"))
    with ZipFile(destination) as archive:
        assert archive.testzip() is None
        assert len(archive.infolist()) == len(files) + 1
        for name, path in files.items():
            assert archive.read(f"HoboKit/{name}") == path.read_bytes(), name


if __name__ == "__main__":
    pack(*sys.argv[1:])
