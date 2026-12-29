import hashlib
import json
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import draft


TAG = "hobokit-5.13.3-r4"
COMMIT = "b" * 40
NOTES = "# HoboKit 5.13.3 r4\n\nОписание выпуска.\n\n"
RUN_ID = 91720394
RUN_URI = f"https://github.com/roadracer/VerseKit/actions/runs/{RUN_ID}/attempts/"
BINARIES = (
    "HoboKit-5.13.3-r4-windows-x64.zip",
    "HoboKit-5.13.3-r4-Setup.exe",
    "HoboKit-5.13.3-r4-linux-x86_64.AppImage",
)
LEGACY = "VerseKit-x86_64.AppImage"
LEGACY_BYTES = b"original AUR application"
INITIAL = (*BINARIES, LEGACY, "SHA256SUMS.txt")
FINAL = (*INITIAL, "hobokit-update.json", "hobokit-update.json.sig", "hobokit-release-p256.pub")


def sha256(data):
    return hashlib.sha256(data).hexdigest()


class DraftTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name) / "fresh"
        self.candidate = Path(temporary.name) / "candidate"
        self.candidate.mkdir()
        self.attested = {name: name.encode() for name in BINARIES}
        self.attested_invocations = {name: [RUN_URI + "1"] for name in BINARIES}
        self.workflow_run = {"id": RUN_ID, "head_branch": TAG, "head_sha": COMMIT, "event": "push",
                             "path": ".github/workflows/release.yml", "status": "completed",
                             "conclusion": "success", "run_attempt": 1}
        self.jobs = [{"name": name, "run_id": RUN_ID, "head_sha": COMMIT, "status": "completed",
                      "conclusion": "success", "run_attempt": 1}
                     for name in ("windows", "linux", "hobokit-windows-checks", "hobokit-draft")]
        for name, data in self.attested.items():
            (self.candidate / name).write_bytes(data)

        self.files = {**self.attested, LEGACY: LEGACY_BYTES}
        self.update_sums()
        self.files.update((name, name.encode()) for name in FINAL[len(INITIAL):])
        self.metadata = {"id": "draft", "tagName": TAG, "isDraft": True, "isPrerelease": False,
                         "name": "HoboKit 5.13.3 r4", "body": NOTES}
        self.reviewed_notes = NOTES
        self.asset_ids = {}
        self.calls = []
        self.views = 0
        self.view_error = None
        self.legacy_download_error = None
        self.listed_releases = []
        self.tag_commit = COMMIT
        self.after_download = None
        run = patch.object(draft.subprocess, "run", side_effect=self.fake_run)
        pin = patch.object(draft, "LEGACY_SHA256", sha256(LEGACY_BYTES))
        self.addCleanup(run.stop)
        self.addCleanup(pin.stop)
        run.start()
        pin.start()

    def update_sums(self):
        self.files["SHA256SUMS.txt"] = "".join(
            f"{sha256(self.files[name])}  {name}\n" for name in (*BINARIES, LEGACY)).encode()

    def fake_run(self, args, **kwargs):
        self.calls.append(args)
        if args[:2] == ["git", "show"]:
            self.assertEqual(args[2], f"{COMMIT}:hobokit/releases/5.13.3-r4.md")
            return subprocess.CompletedProcess(args, 0, stdout=self.reviewed_notes.encode())
        self.assertTrue(kwargs["check"])
        if args[:2] == ["gh", "api"]:
            if args[4:6] == ["-H", "Cache-Control: no-cache"]:
                base = ["--hostname", "github.com", "-H", "Cache-Control: no-cache", "--paginate", "--slurp"]
                runs_route = f"repos/roadracer/VerseKit/actions/workflows/release.yml/runs?event=push&head_sha={COMMIT}&per_page=100"
                jobs_route = f"repos/roadracer/VerseKit/actions/runs/{RUN_ID}/jobs?filter=all&per_page=100"
                if args[2:] == [*base, runs_route]:
                    pages = [{"workflow_runs": [self.workflow_run]}]
                else:
                    self.assertEqual(args[2:], [*base, jobs_route])
                    pages = [{"jobs": self.jobs[:2]}, {"jobs": self.jobs[2:]}]
                return subprocess.CompletedProcess(args, 0, stdout=json.dumps(pages).encode())
            if "--paginate" in args:
                self.assertEqual(args[2:], ["--hostname", "github.com", "--paginate", "--slurp",
                                            "repos/roadracer/VerseKit/releases?per_page=100"])
                return subprocess.CompletedProcess(args, 0, stdout=json.dumps(self.listed_releases).encode())
            self.assertEqual(args[2:], ["--hostname", "github.com", f"repos/roadracer/VerseKit/commits/tags/{TAG}",
                                        "--jq", ".sha"])
            return subprocess.CompletedProcess(args, 0, stdout=self.tag_commit.encode())
        if args[:3] == ["gh", "attestation", "verify"]:
            file = Path(args[3])
            self.assertEqual(file.parent, self.directory)
            self.assertEqual(args[4:], ["--repo", "roadracer/VerseKit", "--hostname", "github.com",
                                        "--signer-workflow", "roadracer/VerseKit/.github/workflows/release.yml",
                                        "--source-ref", f"refs/tags/{TAG}", "--source-digest", COMMIT,
                                        "--format", "json", "--jq",
                                        "[.[].verificationResult.signature.certificate.runInvocationURI]"])
            if file.read_bytes() != self.attested[file.name]:
                raise subprocess.CalledProcessError(1, args)
            return subprocess.CompletedProcess(args, 0, stdout=json.dumps(self.attested_invocations[file.name]).encode())
        if args[0] == "pwsh":
            self.assertEqual(Path(args[3]).name, "verify.ps1")
            self.assertEqual(args[4:8], ["-Tag", TAG, "-Directory", str(self.directory)])
            self.assertEqual((self.directory / "SHA256SUMS.txt").read_bytes(), self.files["SHA256SUMS.txt"])
            return subprocess.CompletedProcess(args, 0)

        self.assertEqual(args[:2], ["gh", "release"])
        action, tag = args[2:4]
        self.assertEqual(args[4:6], ["--repo", "github.com/roadracer/VerseKit"])
        options = args[6:]
        if action == "view":
            self.views += 1
            if self.view_error:
                raise subprocess.CalledProcessError(1, args, stderr=self.view_error)
            assets = [{"name": name, "id": self.asset_ids.get(name, name), "size": len(data),
                       "state": "uploaded", "digest": f"sha256:{sha256(data)}"}
                      for name, data in self.files.items()]
            return subprocess.CompletedProcess(args, 0, stdout=json.dumps({**self.metadata, "assets": assets}).encode())
        if action == "create":
            self.assertEqual(options, ["--verify-tag", "--draft", "--title", self.metadata["name"], "--notes-file", "-"])
            self.assertEqual(kwargs["input"], NOTES.encode())
            self.view_error = None
        elif action == "download":
            if tag == "v5.13.3" and self.legacy_download_error:
                self.assertTrue(kwargs["capture_output"])
                raise subprocess.CalledProcessError(1, args, stderr=self.legacy_download_error)
            directory = Path(options[options.index("--dir") + 1])
            names = [options[index + 1] for index, option in enumerate(options) if option == "--pattern"]
            for name in names:
                data = LEGACY_BYTES if tag == "v5.13.3" else self.files[name]
                (directory / name).write_bytes(data)
            if tag == TAG and self.after_download:
                self.after_download()
        elif action == "upload":
            for filename in options:
                path = Path(filename)
                self.assertNotIn(path.name, self.files)
                self.files[path.name] = path.read_bytes()
        else:
            self.fail(f"Unexpected gh invocation: {args}")
        return subprocess.CompletedProcess(args, 0)

    def run_mode(self, mode, directory=None):
        with patch.object(sys, "argv", ["draft.py", mode, TAG, COMMIT, str(directory or self.directory)]):
            draft.main()

    def mutations(self):
        return [call[2] for call in self.calls if call[:2] == ["gh", "release"]
                and call[2] not in {"view", "download"}]

    def test_product_title_uses_reviewed_heading_and_keeps_technical_tag(self):
        self.files = {}
        self.reviewed_notes = NOTES.replace("5.13.3 r4", "1.0.0")
        self.metadata["body"] = self.reviewed_notes
        self.metadata["name"] = "HoboKit 1.0.0"
        self.run_mode("stage", self.candidate)
        self.metadata["name"] = "HoboKit 5.13.3 r4"
        with self.assertRaisesRegex(ValueError, "title or description differs"):
            self.run_mode("stage", self.candidate)

    def test_create_and_resume_partial_draft(self):
        for existing in ({}, {BINARIES[0]: self.attested[BINARIES[0]]}):
            with self.subTest(existing=existing):
                self.files = dict(existing)
                self.calls.clear()
                (self.candidate / LEGACY).unlink(missing_ok=True)
                self.view_error = None if existing else b"release not found\n"
                self.run_mode("stage", self.candidate)
                self.assertEqual(set(self.files), set(INITIAL))
                self.assertEqual(self.mutations(), ["upload"] if existing else ["create", "upload"])
        self.calls.clear()
        self.run_mode("stage", self.candidate)
        self.assertEqual(self.mutations(), [])

    def test_stage_refuses_invalid_existing_draft_without_mutating(self):
        for item, payload, expected in (
            ("extra.txt", b"extra", "unexpected"),
            (BINARIES[1], b"different setup", "differs from the candidate"),
        ):
            with self.subTest(item=item):
                self.files = {item: payload}
                with self.assertRaisesRegex(ValueError, expected):
                    self.run_mode("stage", self.candidate)
                self.assertEqual(self.mutations(), [])
        self.files = {}
        self.metadata["body"] = "Deutsche Veröffentlichungsnotizen"
        with self.assertRaisesRegex(ValueError, "title or description differs"):
            self.run_mode("stage", self.candidate)
        self.assertEqual(self.mutations(), [])

    def test_stage_does_not_create_on_auth_error(self):
        self.files = {}
        self.view_error = b"HTTP 403: Resource not accessible by integration\n"
        with self.assertRaises(subprocess.CalledProcessError):
            self.run_mode("stage", self.candidate)
        self.assertEqual(self.mutations(), [])

    def test_stage_of_published_r3_directs_operator_to_read_only_verification(self):
        self.legacy_download_error = b"release not found\n"
        with self.assertRaisesRegex(ValueError, "-VerifyOnly"):
            self.run_mode("stage", self.candidate)
        self.assertEqual(self.views, 0)
        self.assertEqual(self.mutations(), [])

    def test_stage_keeps_legacy_download_auth_error(self):
        self.legacy_download_error = b"HTTP 403: Resource not accessible by integration\n"
        with self.assertRaises(subprocess.CalledProcessError):
            self.run_mode("stage", self.candidate)
        self.assertEqual(self.mutations(), [])

    def test_stage_does_not_create_if_draft_exists_but_lookup_failed(self):
        self.view_error = b"release not found\n"
        self.listed_releases = [[{"tag_name": "other"}], [{"tag_name": TAG}]]
        with self.assertRaisesRegex(ValueError, "An existing release could not be inspected"):
            self.run_mode("stage", self.candidate)
        self.assertEqual(self.mutations(), [])

    def test_verify_final_checks_all_fresh_attachments(self):
        self.run_mode("verify-final")
        self.assertEqual({file.name for file in self.directory.iterdir()}, set(FINAL))
        attestations = [Path(call[3]).name for call in self.calls if call[:3] == ["gh", "attestation", "verify"]]
        self.assertEqual(attestations, list(BINARIES))
        signature_checks = [call for call in self.calls if call[0] == "pwsh"]
        self.assertEqual(len(signature_checks), 1)
        self.assertNotIn("-Unsigned", signature_checks[0])
        self.assertEqual(self.views, 2)
        self.assertEqual(self.mutations(), [])

    def test_verify_unsigned_checks_the_unsigned_attachment_set(self):
        self.files = {name: self.files[name] for name in INITIAL}
        self.run_mode("verify-unsigned")
        self.assertEqual({file.name for file in self.directory.iterdir()}, set(INITIAL))
        checks = [call for call in self.calls if call[0] == "pwsh"]
        self.assertEqual(len(checks), 1)
        self.assertIn("-Unsigned", checks[0])

    def test_partial_rerun_checks_the_draft_attempt_for_every_binary(self):
        self.workflow_run["run_attempt"] = 2
        self.jobs.append({**self.jobs[-1], "run_attempt": 2})
        for name in BINARIES:
            self.attested_invocations[name] = [RUN_URI + "1", RUN_URI + "2"]
        self.run_mode("verify-final")

    def test_latest_run_attempt_can_keep_an_earlier_successful_draft_job(self):
        self.workflow_run["run_attempt"] = 2
        self.run_mode("verify-final")

    def test_refuses_wrong_or_missing_certificate_invocation(self):
        self.workflow_run["run_attempt"] = 2
        self.jobs[-1]["run_attempt"] = 2
        for name in BINARIES:
            self.attested_invocations[name] = [RUN_URI + "2"]
        for index, wrong in enumerate((
                [RUN_URI.replace(str(RUN_ID), str(RUN_ID + 1)) + "2"],
                [RUN_URI + "1"], [None], [], RUN_URI + "2")):
            with self.subTest(wrong=wrong):
                self.directory = self.directory.with_name(f"wrong-invocation-{index}")
                self.attested_invocations[BINARIES[index % len(BINARIES)]] = wrong
                with self.assertRaisesRegex(ValueError, "No verified attestation from the successful draft job"):
                    self.run_mode("verify-final")
                self.attested_invocations[BINARIES[index % len(BINARIES)]] = [RUN_URI + "2"]

    def test_refuses_non_push_wrong_tag_or_failed_workflow_run(self):
        matching = self.workflow_run
        for index, fields in enumerate(({"event": "workflow_dispatch"}, {"head_branch": "candidate"},
                                        {"conclusion": "failure"})):
            with self.subTest(fields=fields):
                self.directory = self.directory.with_name(f"wrong-run-{index}")
                self.workflow_run = {**matching, **fields}
                with self.assertRaisesRegex(ValueError, "A unique successful release workflow run"):
                    self.run_mode("verify-final")

    def test_requires_the_latest_attempt_of_each_release_job_to_succeed(self):
        latest = self.jobs
        self.workflow_run["run_attempt"] = 2
        for index, name, jobs in (
                (1, "windows", [{**latest[0], "conclusion": "cancelled"}, *latest[1:]]),
                (2, "hobokit-windows-checks", [*latest[:2], {**latest[2], "conclusion": "skipped"}, latest[3]]),
                (3, "hobokit-draft", latest[:3]),
                (4, "hobokit-windows-checks", [*latest, {**latest[2], "run_attempt": 2, "conclusion": "failure"}]),
        ):
            with self.subTest(name=name, case=index):
                self.directory = self.directory.with_name(f"wrong-job-{index}")
                self.jobs = jobs
                with self.assertRaisesRegex(ValueError, f"Successful release job required: {name}"):
                    self.run_mode("verify-final")

    def test_reads_notes_as_json_without_trimming_terminating_blank_lines(self):
        self.reviewed_notes = NOTES.replace("\n", "\r\n")
        output = StringIO()
        with patch.object(sys, "argv", ["draft.py", "notes", TAG, COMMIT]), redirect_stdout(output):
            draft.main()
        self.assertEqual(json.loads(output.getvalue()), NOTES)
        self.assertEqual(len(self.calls), 1)

    def test_final_refuses_replaced_binary_even_if_checksum_list_matches(self):
        for binary in BINARIES:
            with self.subTest(binary=binary):
                self.directory = self.directory.with_name(binary + ".download")
                self.files[binary] = b"replaced"
                self.update_sums()
                with self.assertRaises(subprocess.CalledProcessError):
                    self.run_mode("verify-final")
                self.files[binary] = self.attested[binary]
        self.assertFalse(any(call[0] == "pwsh" for call in self.calls))
        self.assertEqual(self.mutations(), [])

    def test_final_refuses_incomplete_or_wrong_draft(self):
        archived = dict(self.files)
        metadata = dict(self.metadata)
        for fields, extra, missing in (
            ({"isDraft": False}, None, None),
            ({"tagName": "hobokit-5.13.3-r1"}, None, None),
            ({"body": NOTES + "Zusatz"}, None, None),
            ({"body": NOTES + "\n"}, None, None),
            ({}, "extra.txt", None),
            ({}, None, "hobokit-update.json.sig"),
        ):
            with self.subTest(fields=fields, extra=extra, missing=missing):
                self.metadata = {**metadata, **fields}
                self.files = dict(archived)
                if extra:
                    self.files[extra] = b"extra"
                if missing:
                    del self.files[missing]
                with self.assertRaises(ValueError):
                    self.run_mode("verify-final")
                self.assertFalse(self.directory.exists())
        self.assertEqual(self.mutations(), [])

    def test_final_refuses_draft_changed_during_verification(self):
        self.after_download = lambda: self.asset_ids.update({BINARIES[1]: "replacement-id"})
        with self.assertRaisesRegex(ValueError, "Draft changed during verification"):
            self.run_mode("verify-final")

    def test_final_refuses_remote_tag_at_another_commit(self):
        self.tag_commit = "a" * 40
        with self.assertRaisesRegex(ValueError, "tag does not resolve"):
            self.run_mode("verify-final")
        self.assertFalse(self.directory.exists())


class ProductPackages(unittest.TestCase):
    def test_product_and_compatibility_copies_must_match_even_with_updated_sums(self):
        names = draft.packages("5.13.3-r17", "# HoboKit 1.2.0\n")
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            for name, content in zip(names, (b"zip", b"setup", b"linux", b"zip", b"linux")):
                (directory / name).write_bytes(content)
            for altered in (False, True):
                if altered:
                    (directory / "HoboKit-5.13.3-r17-linux-x86_64.AppImage").write_bytes(b"other")
                sums = "".join(f"{draft.sha256(directory / name)}  {name}\n" for name in names)
                (directory / "SHA256SUMS.txt").write_bytes(sums.encode())
                result = subprocess.run(["pwsh", "-NoProfile", "-File", str(Path(draft.__file__).with_name("verify.ps1")),
                                         "-Unsigned", "-Tag", "hobokit-5.13.3-r17", "-ProductVersion", "1.2.0",
                                         "-Directory", tmp], capture_output=True)
                if altered:
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(b"Compatibility copies differ", result.stderr)
                else:
                    self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
