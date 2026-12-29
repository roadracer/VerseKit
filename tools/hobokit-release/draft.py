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
WORKFLOW_PATH = ".github/workflows/release.yml"
WORKFLOW = f"{REPO}/{WORKFLOW_PATH}"
SIGNED_FILES = ("hobokit-update.json", "hobokit-update.json.sig", "hobokit-release-p256.pub")
LEGACY_FILE = "VerseKit-x86_64.AppImage"
LEGACY_SHA256 = "0696aae8a70359cf86c579f244d77e11f4cee7f0679ae14445a511c64cccd6e6"
LEGACY_TAGS = ("hobokit-5.13.3-r2", "hobokit-5.13.3-r3", "hobokit-5.13.3-r4")
PRE_SPLIT_RELEASE_TAGS = ("hobokit-5.13.3-r1", "hobokit-5.13.3-r2")


def gh(*args, **kwargs):
    return subprocess.run(["gh", *args], check=True, **kwargs)


def release(action, tag, *args, **kwargs):
    return gh("release", action, tag, "--repo", f"github.com/{REPO}", *args, **kwargs)


def check_remote_tag(tag, commit):
    result = gh("api", "--hostname", "github.com", f"repos/{REPO}/commits/tags/{tag}",
                "--jq", ".sha", stdout=subprocess.PIPE)
    if result.stdout.decode("ascii").strip() != commit:
        raise ValueError("GitHub tag does not resolve to the expected source commit")


def successful_draft_invocation(tag, commit):
    def pages(route):
        result = gh("api", "--hostname", "github.com", "-H", "Cache-Control: no-cache", "--paginate", "--slurp",
                    f"repos/{REPO}/actions/{route}&per_page=100", capture_output=True)
        return json.loads(result.stdout)

    runs = [run for page in pages(f"workflows/release.yml/runs?event=push&head_sha={commit}")
            for run in page["workflow_runs"]
            if (run["head_branch"], run["head_sha"], run["event"], run["path"])
            == (tag, commit, "push", WORKFLOW_PATH)]
    if len(runs) != 1 or (runs[0]["status"], runs[0]["conclusion"]) != ("completed", "success"):
        raise ValueError("A unique successful release workflow run is required for the reviewed tag and commit")
    run_id, run_attempt = runs[0]["id"], runs[0]["run_attempt"]
    if type(run_id) is not int or run_id < 1 or type(run_attempt) is not int or run_attempt < 1:
        raise ValueError("Invalid release workflow run ID or attempt")

    jobs = [job for page in pages(f"runs/{run_id}/jobs?filter=all") for job in page["jobs"]]
    # A partial rerun keeps successful jobs from earlier attempts of this run.
    def successful_attempt(name):
        attempts = [job for job in jobs if job["name"] == name]
        if (not attempts or any(type(job["run_attempt"]) is not int
                                or not 1 <= job["run_attempt"] <= run_attempt for job in attempts)):
            raise ValueError(f"Successful release job required: {name}")
        attempts.sort(key=lambda job: job["run_attempt"], reverse=True)
        latest = attempts[0]
        if ((len(attempts) > 1 and attempts[1]["run_attempt"] == latest["run_attempt"])
                or (latest["run_id"], latest["head_sha"], latest["status"], latest["conclusion"])
                != (run_id, commit, "completed", "success")):
            raise ValueError(f"Successful release job required: {name}")
        return latest["run_attempt"]

    for name in ("windows", "linux", "hobokit-windows-checks"):
        successful_attempt(name)
    # The draft job attests all three binaries, including builds reused on a rerun.
    draft_attempt = successful_attempt("hobokit-draft")
    return f"https://github.com/{REPO}/actions/runs/{run_id}/attempts/{draft_attempt}"


def snapshot(tag, notes, expected, *, partial=False, create=False):
    heading = notes.partition("\n")[0]
    legacy = f"# HoboKit {tag.removeprefix('hobokit-').replace('-r', ' r')}"
    if heading != legacy and not re.fullmatch(r"# HoboKit [0-9]+\.[0-9]+\.[0-9]+", heading):
        raise ValueError("Invalid HoboKit release heading")
    title = heading.removeprefix("# ")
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
    bind_run = tag not in PRE_SPLIT_RELEASE_TAGS
    attestations = {}
    for name in binaries:
        args = ("attestation", "verify", str(directory / name), "--repo", REPO, "--hostname", "github.com",
                "--signer-workflow", WORKFLOW, "--source-ref", f"refs/tags/{tag}", "--source-digest", commit)
        if bind_run:
            result = gh(*args, "--format", "json", "--jq",
                        "[.[].verificationResult.signature.certificate.runInvocationURI]", capture_output=True)
            attestations[name] = json.loads(result.stdout)
        else:
            gh(*args)
    verification = Path(__file__).with_name("verify.ps1")
    options = [] if signed else ["-Unsigned"]
    if uses_product_packages(tag):
        options += ["-ProductVersion", notes.partition("\n")[0].removeprefix("# HoboKit ")]
    subprocess.run(["pwsh", "-NoProfile", "-File", str(verification), "-Tag", tag,
                    "-Directory", str(directory), *options], check=True)
    check_remote_tag(tag, commit)
    if snapshot(tag, notes, assets) != before:
        raise ValueError("Draft changed during verification")
    if bind_run:
        invocation = successful_draft_invocation(tag, commit)
        for name, invocations in attestations.items():
            if not isinstance(invocations, list) or invocation not in invocations:
                raise ValueError(f"No verified attestation from the successful draft job attempt for {name}")


def uses_product_packages(tag):
    return not re.fullmatch(r"hobokit-5[.]13[.]3-r(?:[1-9]|1[0-4])", tag)


def packages(slug, notes):
    technical = f"HoboKit-{slug}"
    if not uses_product_packages(f"hobokit-{slug}"):
        return (f"{technical}-windows-x64.zip", f"{technical}-Setup.exe", f"{technical}-linux-x86_64.AppImage")
    match = re.fullmatch(r"# HoboKit ([0-9]+\.[0-9]+\.[0-9]+)", notes.partition("\n")[0])
    if not match:
        raise ValueError("Missing product version")
    public = f"HoboKit-{match[1]}"
    return (f"{public}-windows-x64.zip", f"{public}-Setup.exe", f"{public}-linux-x86_64.AppImage",
            f"{technical}-windows-x64.zip", f"{technical}-linux-x86_64.AppImage")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("stage", "verify-unsigned", "verify-final", "notes"))
    parser.add_argument("tag")
    parser.add_argument("commit", help="full commit SHA of the reviewed release candidate")
    parser.add_argument("directory", type=Path, nargs="?",
                        help="candidate directory for stage or a new directory for verify")
    args = parser.parse_args()
    if not re.fullmatch(r"hobokit-[0-9]+\.[0-9]+\.[0-9]+-r[1-9][0-9]*", args.tag):
        parser.error("invalid HoboKit tag")
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit):
        parser.error("expected a full lowercase Git commit SHA")
    if (args.directory is None) != (args.mode == "notes"):
        parser.error("directory is required for stage and verify modes only")

    slug = args.tag.removeprefix("hobokit-")
    notes = subprocess.check_output(["git", "show", f"{args.commit}:hobokit/releases/{slug}.md"])
    notes = notes.decode("utf-8").replace("\r\n", "\n")
    if not notes.strip():
        raise ValueError("Empty release description in the reviewed commit")
    if args.mode == "notes":
        print(json.dumps(notes))
        return
    check_remote_tag(args.tag, args.commit)
    binaries = packages(slug, notes)
    legacy = (LEGACY_FILE,) if args.tag in LEGACY_TAGS else ()
    assets = (*binaries, *legacy, "SHA256SUMS.txt")
    if args.tag == "hobokit-5.13.3-r14" and args.mode == "verify-final":
        assets += ("HoboKit-1.0.0-windows-x64.zip", "HoboKit-1.0.0-Setup.exe",
                   "HoboKit-1.0.0-linux-x86_64.AppImage", "SHA256SUMS-1.0.0.txt")
    if args.mode == "stage":
        stage(args.tag, args.directory, notes, assets)
    else:
        signed = args.mode == "verify-final"
        metadata = SIGNED_FILES
        if not re.fullmatch(r"5\.13\.3-r(?:[1-9]|1[0-3])", slug):
            metadata += ("hobokit-update-linux.json", "hobokit-update-linux.json.sig")
        if uses_product_packages(args.tag):
            metadata += ("hobokit-product.json", "hobokit-product.json.sig",
                         "hobokit-product-linux.json", "hobokit-product-linux.json.sig")
        verify(args.tag, args.commit, notes, binaries, (*assets, *metadata) if signed else assets,
               args.directory, signed=signed)
    print(f"HoboKit draft {args.mode} succeeded for {args.tag} at {args.commit}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        if isinstance(error, subprocess.CalledProcessError) and error.stderr:
            print(error.stderr.decode("utf-8", errors="replace").strip(), file=sys.stderr)
        sys.exit(f"HoboKit draft check failed: {error}")
