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
                client.close()
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    unittest.main()
