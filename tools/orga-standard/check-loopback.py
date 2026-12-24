"""Verify two members and restart persistence on a disposable loopback org server."""

import argparse
from contextlib import contextmanager
import http.client
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.parse import urlencode


def verify(binary, folder):
    with socket.socket() as reserve:
        reserve.bind(("127.0.0.1", 0))
        port = reserve.getsockname()[1]
    address = f"http://127.0.0.1:{port}"
    api = "/versekit/v1"
    order_id = "test-order"
    item = "Test ore"
    name = f"VerseKit loopback {secrets.token_hex(4)}"
    keys = [secrets.token_hex(20) for _ in range(2)]
    config = folder / "config.json"
    config.write_text(json.dumps({
        "public_url": address, "name": name, "tag": "TEST", "poll_interval": 0,
        "members": [{"id": member, "name": member, "key": key}
                    for member, key in zip(("Writer", "Reader"), keys)],
        "orders": [{"id": order_id, "title": "Test order",
                    "items": [{"item": item, "quantity": 10, "unit": "scu"}]}],
    }), encoding="utf-8")
    env = {key: value for key, value in os.environ.items()
           if not key.upper().startswith("VERSEKIT_ORG_") and key.upper() != "TESTBETRIEB"}
    env.update(VERSEKIT_ORG_TESTBETRIEB="1", VERSEKIT_ORG_UPDATE_CHECK="0", VERSEKIT_ORG_ADMIN="off")

    def request(method, path, status=200, token=None, form=None, body=None, idempotency=None, is_json=True):
        headers = {"Accept-Language": "en"}
        if token:
            headers["Authorization"] = f"Bearer {token}"
        if idempotency:
            headers["Idempotency-Key"] = idempotency
        data = None
        if form is not None:
            data = urlencode(form, doseq=True)
            headers["Content-Type"] = "application/x-www-form-urlencoded"
        if body is not None:
            data = json.dumps(body)
            headers["Content-Type"] = "application/json"
        connection = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
        try:
            connection.request(method, path, body=data, headers=headers)
            response = connection.getresponse()
            payload = response.read()
            assert response.status == status, f"{method} {path}: expected {status}, got {response.status}"
            return json.loads(payload) if is_json else payload.decode()
        finally:
            connection.close()

    @contextmanager
    def server():
        args = [str(binary), "--listen", f"127.0.0.1:{port}", "--config", str(config),
                "--state", str(folder / "state.json")]
        with subprocess.Popen(args, cwd=folder, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as process:
            try:
                deadline = time.monotonic() + 8
                while True:
                    assert process.poll() is None, "org server exited during startup"
                    try:
                        assert request("GET", "/healthz") == {"status": "ok"}
                        break
                    except (OSError, http.client.RemoteDisconnected):
                        if time.monotonic() >= deadline:
                            raise
                        time.sleep(0.1)
                discovery = request("GET", "/.well-known/versekit-org.json")
                assert discovery["org"]["name"] == name and discovery["versions"]["1"]["api_base"] == address + api
                yield
            finally:
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=5)

    def login(key, scopes):
        code = request("POST", api + "/device/code", form={"client_id": "versekit", "scope": " ".join(scopes)})
        token_form = {
            "grant_type": "urn:ietf:params:oauth:grant-type:device_code", "client_id": "versekit",
            "device_code": code["device_code"],
        }
        assert request("POST", api + "/token", 400, form=token_form)["error"] == "authorization_pending"
        request("POST", "/device", is_json=False, form={
            "user_code": code["user_code"], "key": key, "action": "approve", "scope": scopes,
        })
        return request("POST", api + "/token", form=token_form)["access_token"]

    read_scopes = ["stock:read", "blueprints:read", "orders:read"]
    write_scopes = ["stock:write", "blueprints:write", "orders:write"]
    deliveries = api + f"/orders/{order_id}/deliveries"
    delivery = {"items": [{"item": item, "quantity": 4}]}

    def read_changes(reader):
        stock = request("GET", api + "/stock", token=reader)["items"]
        assert len(stock) == 1 and stock[0]["item"] == item and stock[0]["member"] == "Writer"
        assert stock[0]["quantity"] == 12
        assert request("GET", api + "/blueprints", token=reader)["blueprints"] == [
            {"name": "Test blueprint", "holders": ["Writer"]}
        ]
        orders = request("GET", api + "/orders", token=reader)["orders"]
        assert orders[0]["id"] == order_id and orders[0]["items"][0]["delivered"] == 4

    with server():
        print("OK: health and discovery on 127.0.0.1")
        writer = login(keys[0], read_scopes + write_scopes)
        reader = login(keys[1], read_scopes)
        assert request("GET", api + "/me", token=writer)["member"]["name"] == "Writer"
        assert request("GET", api + "/me", token=reader)["member"]["name"] == "Reader"
        print("OK: independent logins by code")
        request("GET", api + "/stock", 401)
        request("PUT", api + "/stock/mine", 403, token=reader, body={"items": []})
        request("PUT", api + "/blueprints/mine", 403, token=reader, body={"blueprints": []})
        request("POST", deliveries, 403, token=reader, body=delivery, idempotency="reader")
        print("OK: unauthenticated read and read-only writes refused")
        request("PUT", api + "/stock/mine", token=writer, body={"items": [{"item": item, "quantity": 12}]})
        request("PUT", api + "/blueprints/mine", token=writer, body={"blueprints": ["Test blueprint"]})
        result = request("POST", deliveries, 201, token=writer, body=delivery, idempotency="writer")
        assert request("POST", deliveries, 201, token=writer, body=delivery, idempotency="writer") == result
        read_changes(reader)
        print("OK: stock, blueprints and one delivery visible to the second client")
    with server():
        # A fresh access token after restart, then the same reads and replay of the same delivery.
        reader = login(keys[1], read_scopes)
        writer = login(keys[0], read_scopes + write_scopes)
        assert request("POST", deliveries, 201, token=writer, body=delivery, idempotency="writer") == result
        read_changes(reader)
        print("OK: server process restarted, data and delivery idempotency persisted")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orgserver", type=Path, help="path to the local versekit-orgserver application")
    arguments = parser.parse_args()
    with TemporaryDirectory(prefix="versekit-org-loopback-") as temporary:
        verify(arguments.orgserver.resolve(strict=True), Path(temporary))
