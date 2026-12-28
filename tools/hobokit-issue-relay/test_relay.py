# SPDX-License-Identifier: GPL-3.0-only

import http.client
import json
import pathlib
import tempfile
import threading
import unittest

import relay


REPORT = {
    "public_consent": True,
    "description": "Steps\n# Heading\n＠org/team",
    "build": "5.13.2 r1",
    "platform": "Windows x64",
    "language": "ru",
}


FULL = REPORT | {
    "title": "# Title", "expected": "It works", "details": "HoboKit 5.13.3 r9\n## System", "platform": "Linux x64",
}


class MockPublisher:
    def __init__(self):
        self.bodies = []
        self.uncertain = False

    def installation_token(self):
        return "mock"

    def create_issue(self, token, title, body):
        assert token == "mock"
        self.bodies.append(body)
        self.title = title
        if self.uncertain:
            raise TimeoutError
        return 40 + len(self.bodies)


    labels = []
    state = "open"

    def issue(self, token, number):
        return {"number": number, "title": self.title, "body": self.bodies[0],
                "comments": 21, "state": self.state, "labels": self.labels}

    def comments(self, token, number, page):
        return [{"id": i + 1, "body": "response", "created_at": "2026-01-01", "user": {"login": "dev"}}
                for i in range((page - 1) * 20, min(page * 20, 21))]

    def comment(self, token, number, body):
        self.bodies.append(body)
        if self.uncertain:
            raise TimeoutError
        return 21

    def reconcile(self, token, number, marker, reserved):
        if self.bodies[-1].startswith(marker):
            return 21 if number else 41
        return None


class TestRelay(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.now = 10 * relay.DAY
        self.publisher = MockPublisher()
        database = pathlib.Path(self.temp.name) / "reports.sqlite3"
        self.relay = relay.Relay(database, b"fixture", self.publisher, now=lambda: self.now)

    def test_explicit_consent_validation_and_plain_text(self):
        self.assertEqual(relay.validate(relay.json_bytes(REPORT)), REPORT)
        self.assertIn("\n    # Heading\n    ＠org/team", relay.issue_body(REPORT))
        invalid = (
            REPORT | {"public_consent": False},
            REPORT | {"description": "@org/team"},
            REPORT | {"description": "\u202e"},
            REPORT | {"description": "я" * 2001},
            REPORT | {"language": []},
            REPORT | {"build": "5.13.2\nInjected"},
            REPORT | {"attachments": ["private"]},
        )
        for item in invalid:
            with self.subTest(item=str(item)[:85]), self.assertRaises(ValueError):
                relay.validate(relay.json_bytes(item))
        with self.assertRaises(ValueError):
            relay.validate(relay.json_bytes(REPORT).replace(b'"public_consent":', b'"public_consent":false,"public_consent":'))

    def test_full_report_fills_title_and_sections(self):
        self.assertEqual(relay.validate(relay.json_bytes(FULL)), FULL)
        self.assertEqual(self.relay.submit("127.0.0.1", FULL)[0], 201)
        self.assertEqual(self.publisher.title, "# Title")
        body = self.publisher.bodies[0]
        self.assertIn("### Expected\n\n    It works", body)
        self.assertIn("\n    ## System", body)
        for bad in ({"title": ""}, {"title": "a\nb"}, {"details": "x" * 32_001}, {"expected": "@org"}, {"details": 1}):
            with self.subTest(bad=str(bad)[:40]), self.assertRaises(ValueError):
                relay.validate(relay.json_bytes(FULL | bad))
        del (partial := dict(FULL))["details"]
        with self.assertRaises(ValueError):
            relay.validate(relay.json_bytes(partial))

    def test_publication_response_duplicates_and_rate_limit(self):
        self.assertEqual(self.relay.submit("127.0.0.1", REPORT), (201, {"issue": 41}))
        self.assertEqual(self.relay.submit("127.0.0.1", REPORT), (200, {"issue": 41}))
        self.assertEqual(len(self.publisher.bodies), 1)
        for index in range(2):
            self.assertEqual(self.relay.submit("127.0.0.1", REPORT | {"description": str(index)})[0], 201)
        extra = REPORT | {"description": "another report"}
        self.assertEqual(self.relay.submit("127.0.0.1", extra)[0], 429)
        self.now += relay.HOUR + 1
        self.assertEqual(self.relay.submit("127.0.0.1", extra)[0], 201)

    def test_unknown_upstream_outcome_does_not_create_twice(self):
        self.publisher.uncertain = True
        self.assertEqual(self.relay.submit("127.0.0.1", REPORT)[0], 409)
        self.publisher.uncertain = False
        self.assertEqual(self.relay.submit("127.0.0.1", REPORT)[0], 409)
        self.assertEqual(len(self.publisher.bodies), 1)

    def ticket(self, **fields):
        raw = relay.json_bytes({"key": "a" * 64} | fields)
        return self.relay.ticket("127.0.0.1", relay.ticket_request(raw))

    def test_ticket_identity_consent_and_limits(self):
        for bad in [{"page": 1, "issue": 41}, {"page": True}, {"key": "bad", "page": 1},
                    {"reply": "text", "operation": "b" * 64, "public_consent": False},
                    {"reply": "@ping", "operation": "b" * 64, "public_consent": True}]:
            with self.assertRaises(ValueError):
                self.ticket(**bad)
        self.assertEqual(self.ticket(report=FULL), (201, {"issue": 41}))
        self.assertEqual(self.ticket(key="b" * 64, page=1)[0], 404)
        self.assertEqual(self.ticket(key="b" * 64, report=FULL), (201, {"issue": 42}))
        self.assertEqual(self.ticket(report=REPORT)[0], 409)
        self.assertEqual(self.ticket(key="c" * 64, report=FULL)[0], 201)
        self.assertEqual(self.ticket(key="d" * 64, report=FULL)[0], 429)
        self.now += 2 * relay.DAY
        self.assertEqual(self.ticket(report=FULL), (200, {"issue": 41}))
        self.assertEqual(len(self.publisher.bodies), 3)
        self.assertNotIn("a" * 64, "".join(self.publisher.bodies))

    def test_lost_acknowledgements_and_thread(self):
        self.publisher.uncertain = True
        self.assertEqual(self.ticket(report=FULL)[0], 409)
        self.assertEqual(self.ticket(report=FULL), (200, {"issue": 41}))
        self.assertEqual(self.ticket(page=1)[1]["status"], "open")
        reply = {"operation": "e" * 64, "reply": "Thanks", "public_consent": True}
        self.assertEqual(self.ticket(key="c" * 64, **reply)[0], 404)
        self.assertEqual(self.ticket(**reply)[0], 409)
        self.assertEqual(self.ticket(**reply), (200, {"issue": 41}))
        self.assertEqual(self.ticket(**reply), (200, {"issue": 41}))
        self.assertEqual(self.ticket(**(reply | {"reply": "changed"}))[0], 409)
        self.assertEqual(len(self.publisher.bodies), 2)
        self.assertNotIn("Diagnostics", self.publisher.bodies[-1])
        self.assertNotIn("a" * 64, self.publisher.bodies[-1])
        self.publisher.labels = [{"name": "question"}]
        first = self.ticket(page=1)[1]
        self.assertEqual(first["status"], "needs_reply")
        self.assertTrue(first["more"])
        self.assertEqual(first["messages"][0]["author"], "dev")
        self.assertFalse(first["messages"][0]["mine"])
        last = self.ticket(page=2)[1]
        self.assertEqual(self.ticket(page=0)[1], last)
        self.assertEqual(last["page"], 2)
        self.assertTrue(last["messages"][0]["mine"])
        self.assertFalse(last["more"])
        self.publisher.state = "closed"
        self.assertEqual(self.ticket(page=1)[1]["status"], "closed")
        self.assertEqual(self.ticket(**(reply | {"operation": "f" * 64}))[0], 422)
        self.assertEqual(len(self.publisher.bodies), 2)

    def test_recovery_requires_our_app_and_exact_marker(self):
        github = relay.GitHub(123, 123, "unused")
        github.request = lambda *args: [
            {"body": "marker", "performed_via_github_app": {"id": 321}, "number": 45},
            {"body": "other", "performed_via_github_app": {"id": 123}, "number": 46},
            {"body": "marker", "performed_via_github_app": {"id": 123}, "number": 47}]
        self.assertEqual(github.reconcile("stub", None, "marker"), 47)
        self.assertIsNone(github.reconcile("stub", None, "missing"))

    def test_recover_comment_beyond_sixty_results(self):
        github = relay.GitHub(123, 123, "unused")

        def request(path, token):
            self.assertIn("/41/comments?since=1970-01-01T00:05:00Z&", path)
            if path.endswith("&page=4"):
                return [{"body": "marker", "performed_via_github_app": {"id": 123}, "id": 61}]
            return [{}] * 20

        github.request = request
        self.assertEqual(github.reconcile("stub", 41, "marker", 600), 61)

    def test_http_endpoint_requires_proxy_and_sends_only_one_github_request(self):
        with relay.Server(("127.0.0.1", 0), self.relay, "fixture-token") as server:
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                client = http.client.HTTPConnection(*server.server_address, timeout=5)

                def request(method="POST", path=relay.ROUTE, raw=None, **extra):
                    headers = {"Content-Type": "application/json", "X-HoboKit-Client-IP": "127.0.0.1"} | extra
                    client.request(method, path, body=raw if raw is not None else relay.json_bytes(REPORT), headers=headers)
                    result = client.getresponse()
                    return result.status, json.loads(result.read())

                via = {"X-HoboKit-Proxy": "fixture-token"}
                self.assertEqual(request(method="GET")[0], 200)
                self.assertEqual(request(path="/unexpected", **via)[0], 404)
                self.assertEqual(request()[0], 403)
                self.assertEqual(request(raw=b" " * (relay.MAX_BYTES + 1), **via)[0], 413)
                self.assertEqual(request(**via), (201, {"issue": 41}))
                self.assertEqual(request(**via), (200, {"issue": 41}))
                self.assertEqual(len(self.publisher.bodies), 1)
                raw = relay.json_bytes({"key": "a" * 64, "report": FULL})
                self.assertEqual(request(path=relay.TICKETS, raw=raw)[0], 403)
                self.assertEqual(request(path=relay.TICKETS, raw=raw, **via), (201, {"issue": 42}))
                self.assertEqual(request(path=relay.TICKETS, raw=raw, **via), (200, {"issue": 42}))
                client.close()
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    unittest.main()
