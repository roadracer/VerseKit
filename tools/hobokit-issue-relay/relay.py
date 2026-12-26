#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Loopback HTTP service behind the Hobo Security HTTPS reverse proxy."""

import base64
import contextlib
import hashlib
import hmac
import http.server
import ipaddress
import json
import os
import re
import sqlite3
import subprocess
import sys
import threading
import time
import unicodedata
import urllib.request

ROUTE = "/api/hobokit/v1/issues"
ISSUES = "https://api.github.com/repos/roadracer/VerseKit/issues"
TITLE = "HoboKit bug report"
MAX_BYTES = 98_304
# Longest text per field in bytes. Clients up to r8 send the description alone.
FIELDS = {"title": 200, "description": 4_000, "expected": 2_000, "details": 32_000}
OLD_FIELDS = {"public_consent", "description", "build", "platform", "language"}
HOUR = 3600
DAY = 24 * HOUR


def json_bytes(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()


def no_duplicate_keys(pairs):
    data = {}
    for key, value in pairs:
        if key in data:
            raise ValueError("duplicate key")
        data[key] = value
    return data


def validate(raw):
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=no_duplicate_keys)
    if (
        not isinstance(data, dict)
        or set(data) not in (OLD_FIELDS, OLD_FIELDS | set(FIELDS))
        or data["public_consent"] is not True
    ):
        raise ValueError("requires explicit public consent and known fields")
    for name, limit in FIELDS.items():
        if name not in data:
            continue
        text = data[name]
        if (
            not isinstance(text, str)
            or len(text.encode()) > limit
            or (name in ("title", "description") and not text.strip())
            or (name == "title" and "\n" in text)
            or any(c != "\n" and (c == "@" or unicodedata.category(c) in {"Cc", "Cf", "Cs"}) for c in text)
        ):
            raise ValueError(f"invalid {name}")
    if not isinstance(data["build"], str) or not re.fullmatch(
        r"[0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5} r[1-9][0-9]{0,4}", data["build"]
    ):
        raise ValueError("invalid build")
    if data["platform"] not in ("Windows x64", "Linux x64") or data["language"] not in ("de", "en", "ru"):
        raise ValueError("invalid diagnostics")
    return data


def issue_body(data):
    diagnostics = (
        f"HoboKit {data['build']}\n{data['platform']}\nLanguage: {data['language']}"
    )

    def block(name):
        # Indented, the text of the player stays plain text.
        return "\n".join(f"    {line}" for line in data[name].split("\n"))

    parts = ["### What happened", block("description")]
    if data.get("expected"):
        parts += ["### Expected", block("expected")]
    parts += ["### Diagnostics", diagnostics]
    if data.get("details"):
        parts.append(block("details"))
    return "\n\n".join(parts)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_args, **_kwargs):
        return None


class GitHub:
    def __init__(self, app_id, installation_id, key_file):
        self.app_id = app_id
        self.token_url = f"https://api.github.com/app/installations/{installation_id}/access_tokens"
        self.key_file = key_file
        self.http = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())

    def post(self, url, credentials, data, status):
        request = urllib.request.Request(
            url, method="POST", data=json_bytes(data),
            headers={
                "Authorization": f"Bearer {credentials}",
                "Accept": "application/vnd.github+json",
                "Content-Type": "application/json",
                "User-Agent": "HoboKit-Issue-Relay",
                "X-GitHub-Api-Version": "2026-03-10",
            },
        )
        with self.http.open(request, timeout=8) as response:
            raw = response.read(65_537)
            if response.status != status or len(raw) > 65_536:
                raise ValueError("unexpected GitHub response")
            return json.loads(raw)

    def installation_token(self):
        def b64(data):
            return base64.urlsafe_b64encode(data).rstrip(b"=")

        now = int(time.time())
        claims = {"iss": self.app_id, "iat": now - 60, "exp": now + 480}
        message = b64(b'{"alg":"RS256","typ":"JWT"}') + b"." + b64(json_bytes(claims))
        signed = subprocess.run(
            ["openssl", "dgst", "-sha256", "-sign", self.key_file],
            input=message, check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=5,
        )
        jwt = (message + b"." + b64(signed.stdout)).decode("ascii")
        token = self.post(
            self.token_url, jwt, {"repositories": ["VerseKit"], "permissions": {"issues": "write"}}, 201
        )["token"]
        if not isinstance(token, str) or not token.isascii() or not token.isprintable():
            raise ValueError("invalid GitHub token")
        return token

    def create_issue(self, token, title, body):
        number = self.post(ISSUES, token, {"title": title, "body": body, "labels": ["bug"]}, 201)["number"]
        if type(number) is not int or not 0 < number <= 2**32 - 1:
            raise ValueError("invalid GitHub issue number")
        return number


class Relay:
    def __init__(self, database, pepper, publisher, now=time.time):
        self.database = database
        self.pepper = pepper
        self.publisher = publisher
        self.now = now
        with self.connect() as db:
            db.execute(
                "CREATE TABLE IF NOT EXISTS reports("
                "body BLOB PRIMARY KEY, client BLOB NOT NULL, created INTEGER NOT NULL,"
                " state INTEGER NOT NULL)"
            )

    def connect(self):
        return contextlib.closing(sqlite3.connect(self.database, isolation_level=None))

    def fingerprint(self, label, value):
        return hmac.digest(self.pepper, label + b"\x00" + value, hashlib.sha256)

    def submit(self, client, report):
        now = int(self.now())
        body = self.fingerprint(b"body", json_bytes(report))
        address = self.fingerprint(b"client", client.encode("ascii"))
        with self.connect() as db, db:
            db.execute("BEGIN IMMEDIATE")
            db.execute("DELETE FROM reports WHERE created <= ?", (now - DAY,))
            previous = db.execute("SELECT state FROM reports WHERE body = ?", (body,)).fetchone()
            if previous:
                if previous[0] > 0:
                    return 200, {"issue": previous[0]}
                return 409, {"error": "publication_unconfirmed"}
            counted = db.execute(
                "SELECT COUNT(*), COUNT(CASE WHEN client = ? THEN 1 END),"
                " COUNT(CASE WHEN created > ? THEN 1 END) FROM reports WHERE created > ?",
                (address, now - 60, now - HOUR),
            ).fetchone()
            if counted[0] >= 20 or counted[1] >= 3 or counted[2] >= 5:
                return 429, {"error": "rate_limited"}
            db.execute("INSERT INTO reports VALUES (?, ?, ?, 0)", (body, address, now))
        try:
            token = self.publisher.installation_token()
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
            # GitHub did not receive any issue creation request. Keep the reservation as a
            # rate-limit entry, but permit the same content to be explicitly retried later.
            with self.connect() as db:
                db.execute("UPDATE reports SET body = randomblob(32) WHERE body = ?", (body,))
            return 503, {"error": "unavailable"}
        try:
            number = self.publisher.create_issue(token, report.get("title", TITLE), issue_body(report))
        except (OSError, ValueError, KeyError, TypeError):
            # The request may have made it to GitHub. Do not retry an uncertain publication.
            return 409, {"error": "publication_unconfirmed"}
        with self.connect() as db:
            db.execute("UPDATE reports SET state = ? WHERE body = ?", (number, body))
        return 201, {"issue": number}


class Server(http.server.ThreadingHTTPServer):
    def __init__(self, address, relay, proxy_token):
        self.relay = relay
        self.proxy_token = proxy_token
        self.slots = threading.BoundedSemaphore(8)
        super().__init__(address, Handler)

    def process_request(self, request, client_address):
        if not self.slots.acquire(blocking=False):
            self.shutdown_request(request)
            return
        try:
            super().process_request(request, client_address)
        except Exception:
            self.slots.release()
            raise

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.slots.release()

    def handle_error(self, _request, _client_address):
        print("issue relay request failed", file=sys.stderr)


class Handler(http.server.BaseHTTPRequestHandler):
    timeout = 5

    def log_message(self, _format, *_args):
        # The proxy should also suppress access logs for this location.
        pass

    def reply(self, status, data):
        raw = json_bytes(data)
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        if self.path == ROUTE:
            self.reply(200, {"service": "hobokit-issue-relay", "version": 2})
        else:
            self.reply(404, {"error": "not_found"})

    def do_POST(self):
        if self.path != ROUTE:
            self.reply(404, {"error": "not_found"})
            return
        lengths = self.headers.get_all("Content-Length", [])
        addresses = self.headers.get_all("X-HoboKit-Client-IP", [])
        proxy_tokens = self.headers.get_all("X-HoboKit-Proxy", [])
        if (
            len(proxy_tokens) != 1
            or not proxy_tokens[0].isascii()
            or not hmac.compare_digest(proxy_tokens[0], self.server.proxy_token)
        ):
            self.reply(403, {"error": "invalid_proxy"})
            return
        if (
            self.headers.get_all("Content-Type") != ["application/json"]
            or "Transfer-Encoding" in self.headers
            or len(lengths) != 1
            or not re.fullmatch(r"[0-9]{1,6}", lengths[0])
            or len(addresses) != 1
        ):
            self.reply(400, {"error": "invalid_request"})
            return
        size = int(lengths[0])
        if not 0 < size <= MAX_BYTES:
            self.reply(413, {"error": "too_large"})
            return
        try:
            ip = ipaddress.ip_address(addresses[0])
            if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped:
                ip = ip.ipv4_mapped
            client = str(ipaddress.ip_network(f"{ip}/64", strict=False)) if ip.version == 6 else str(ip)
            raw = self.rfile.read(size)
            if len(raw) != size:
                raise ValueError("incomplete body")
            report = validate(raw)
        except (ValueError, RecursionError, TimeoutError):
            self.reply(400, {"error": "invalid_request"})
            return
        try:
            status, data = self.server.relay.submit(client, report)
        except sqlite3.Error:
            self.reply(503, {"error": "unavailable"})
            return
        self.reply(status, data)


def main():
    os.umask(0o077)
    try:
        pepper = bytes.fromhex(os.environ["HOBOKIT_RELAY_PEPPER"])
        proxy_token = os.environ["HOBOKIT_RELAY_PROXY_TOKEN"]
        if len(pepper) != 32 or not re.fullmatch(r"[a-fA-F0-9]{64}", proxy_token):
            raise ValueError("relay secret length")
        app_id = int(os.environ["HOBOKIT_GITHUB_APP_ID"])
        installation_id = int(os.environ["HOBOKIT_GITHUB_INSTALLATION_ID"])
        if min(app_id, installation_id) <= 0:
            raise ValueError("identifier")
        publisher = GitHub(app_id, installation_id, os.environ["HOBOKIT_GITHUB_KEY_FILE"])
        relay = Relay(os.environ["HOBOKIT_RELAY_DATABASE"], pepper, publisher)
        with Server(("127.0.0.1", 8769), relay, proxy_token) as server:
            server.serve_forever()
    except (OSError, KeyError, ValueError, sqlite3.Error):
        raise SystemExit("Cannot start issue relay. Check service configuration and permissions.") from None


if __name__ == "__main__":
    main()
