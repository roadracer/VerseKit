"""Stage HoboKit assets or verify a fresh download of a release draft."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile


REPO = "roadracer/VerseKit"
WORKFLOW = f"{REPO}/.github/workflows/release.yml"
SIGNED_FILES = ("hobokit-update.json", "hobokit-update.json.sig", "hobokit-release-p256.pub")
LEGACY_FILE = "VerseKit-x86_64.AppImage"
LEGACY_SHA256 = "0696aae8a70359cf86c579f244d77e11f4cee7f0679ae14445a511c64cccd6e6"
LEGACY_TAGS = ("hobokit-5.13.3-r2", "hobokit-5.13.3-r3")


def gh(*args, **kwargs):
    return subprocess.run(["gh", *args], check=True, **kwargs)


def release(action, tag, *args, **kwargs):
    return gh("release", action, tag, "--repo", f"github.com/{REPO}", *args, **kwargs)


def check_remote_tag(tag, commit):
    result = gh("api", "--hostname", "github.com", f"repos/{REPO}/commits/tags/{tag}",
                "--jq", ".sha", stdout=subprocess.PIPE)
    if result.stdout.decode("ascii").strip() != commit:
        raise ValueError("GitHub tag does not resolve to the expected source commit")


def snapshot(tag, notes, expected, *, partial=False, create=False):
    title = f"HoboKit {tag.removeprefix('hobokit-').replace('-r', ' r')}"
    fields = "id,tagName,name,body,isDraft,isPrerelease,assets"
    try:
        result = release("view", tag, "--json", fields, capture_output=True)
    except subprocess.CalledProcessError as error:
        if not create or error.returncode != 1 or error.stderr.strip() != b"release not found":
            raise
        # A failed draft lookup must not lead to another draft for the same tag.
        releases = gh("api", "--hostname", "github.com", "--paginate", "--slurp",
                      f"repos/{REPO}/releases?per_page=100", stdout=subprocess.PIPE)
        if any(item["tag_name"] == tag for page in json.loads(releases.stdout) for item in page):
            raise ValueError("An existing release could not be inspected with gh release view")
        release("create", tag, "--verify-tag", "--draft", "--title", title,
                "--notes-file", "-", input=notes.encode("utf-8"))
        result = release("view", tag, "--json", fields, capture_output=True)

    draft = json.loads(result.stdout)
    if (not draft["id"] or draft["tagName"] != tag or draft["isDraft"] is not True
            or draft["isPrerelease"] is not False):
        raise ValueError("GitHub release is not the expected draft")
    if draft["name"] != title or (draft["body"] or "").replace("\r\n", "\n") != notes:
        raise ValueError("Draft title or description differs from the reviewed release notes")
    assets = {}
    for asset in draft["assets"]:
        name = asset["name"]
        if name not in expected or name in assets or not asset["id"] or asset["state"] != "uploaded":
            raise ValueError("Draft has an unexpected, duplicate or incomplete attachment")
        assets[name] = (asset["id"], asset["size"], asset.get("digest"))
    if not partial and assets.keys() != set(expected):
        raise ValueError("Draft is missing expected attachments")
    return draft["id"], assets


def download(tag, directory, names):
    patterns = [arg for name in names for arg in ("--pattern", name)]
    release("download", tag, "--dir", str(directory), *patterns)
    paths = list(directory.iterdir())
    if {path.name for path in paths} != set(names) or any(not path.is_file() for path in paths):
        raise ValueError("Downloaded files differ from the expected attachment list")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as artifact:
        for chunk in iter(lambda: artifact.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def stage(tag, candidate, notes, assets):
    if LEGACY_FILE in assets and not (candidate / LEGACY_FILE).exists():
        try:
            release("download", "v5.13.3", "--pattern", LEGACY_FILE, "--dir", str(candidate),
                    capture_output=True)
        except subprocess.CalledProcessError as error:
            if error.returncode != 1 or error.stderr.strip() != b"release not found":
                raise
            raise ValueError("The source release v5.13.3 is absent. For an already public HoboKit "
                             "release, use its publication script with -VerifyOnly and the same commit and release ID.") from error
    digests = {}
    for name in assets[:-1]:
        path = candidate / name
        if not path.stat().st_size:
            raise ValueError(f"Empty candidate attachment: {name}")
        digests[name] = sha256(path)
    if LEGACY_FILE in digests and digests[LEGACY_FILE] != LEGACY_SHA256:
        raise ValueError("Wrong AUR AppImage")
    sums = candidate / "SHA256SUMS.txt"
    sums.write_bytes("".join(f"{digest}  {name}\n" for name, digest in digests.items()).encode("ascii"))
    digests[sums.name] = sha256(sums)

    draft_id, existing = snapshot(tag, notes, assets, partial=True, create=True)

    def compare(downloaded):
        with tempfile.TemporaryDirectory(prefix="hobokit-draft-") as temporary:
            directory = Path(temporary)
            download(tag, directory, downloaded)
            for name in downloaded:
                if sha256(directory / name) != digests[name]:
                    raise ValueError(f"Draft attachment differs from the candidate: {name}")

    if existing:
        compare(existing)
        if snapshot(tag, notes, assets, partial=True) != (draft_id, existing):
            raise ValueError("Draft changed while checking existing attachments")
    missing = [str(candidate / name) for name in assets if name not in existing]
    if missing:
        release("upload", tag, *missing)
        current = snapshot(tag, notes, assets)
        if current[0] != draft_id or any(current[1][name] != asset for name, asset in existing.items()):
            raise ValueError("Draft or existing attachments changed during upload")
        compare(assets)
        if snapshot(tag, notes, assets) != current:
            raise ValueError("Draft changed while checking uploaded attachments")


def verify(tag, commit, notes, binaries, assets, directory, *, signed):
    before = snapshot(tag, notes, assets)
    directory.mkdir()
    download(tag, directory, assets)
    for name in binaries:
        gh("attestation", "verify", str(directory / name), "--repo", REPO, "--hostname", "github.com",
           "--signer-workflow", WORKFLOW, "--source-ref", f"refs/tags/{tag}", "--source-digest", commit)
    verification = Path(__file__).with_name("verify.ps1")
    unsigned = [] if signed else ["-Unsigned"]
    subprocess.run(["pwsh", "-NoProfile", "-File", str(verification), "-Tag", tag,
                    "-Directory", str(directory), *unsigned], check=True)
    check_remote_tag(tag, commit)
    if snapshot(tag, notes, assets) != before:
        raise ValueError("Draft changed during verification")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("stage", "verify-unsigned", "verify-final"))
    parser.add_argument("tag")
    parser.add_argument("commit", help="full commit SHA of the reviewed release candidate")
    parser.add_argument("directory", type=Path, help="candidate directory for stage or a new directory for verify")
    args = parser.parse_args()
    if not re.fullmatch(r"hobokit-[0-9]+\.[0-9]+\.[0-9]+-r[1-9][0-9]*", args.tag):
        parser.error("invalid HoboKit tag")
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit):
        parser.error("expected a full lowercase Git commit SHA")

    slug = args.tag.removeprefix("hobokit-")
    notes = subprocess.check_output(["git", "show", f"{args.commit}:hobokit/releases/{slug}.md"])
    notes = notes.decode("utf-8").replace("\r\n", "\n")
    if not notes.strip():
        raise ValueError("Empty release description in the reviewed commit")
    check_remote_tag(args.tag, args.commit)
    stem = f"HoboKit-{slug}"
    binaries = (f"{stem}-windows-x64.zip", f"{stem}-Setup.exe", f"{stem}-linux-x86_64.AppImage")
    legacy = (LEGACY_FILE,) if args.tag in LEGACY_TAGS else ()
    assets = (*binaries, *legacy, "SHA256SUMS.txt")
    if args.mode == "stage":
        stage(args.tag, args.directory, notes, assets)
    else:
        signed = args.mode == "verify-final"
        verify(args.tag, args.commit, notes, binaries, (*assets, *SIGNED_FILES) if signed else assets,
               args.directory, signed=signed)
    print(f"HoboKit draft {args.mode} succeeded for {args.tag} at {args.commit}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        if isinstance(error, subprocess.CalledProcessError) and error.stderr:
            print(error.stderr.decode("utf-8", errors="replace").strip(), file=sys.stderr)
        sys.exit(f"HoboKit draft check failed: {error}")
