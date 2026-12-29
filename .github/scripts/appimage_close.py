"""Close the real X11 window and require its complete AppImage session to exit."""

import ctypes
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

from Xlib import X, display, protocol


def main_window(screen, runtime, group):
    pid_atom = screen.intern_atom("_NET_WM_PID")
    for window in screen.screen().root.query_tree().children:
        prop = window.get_full_property(pid_atom, X.AnyPropertyType)
        if not prop or window.get_attributes().map_state != X.IsViewable:
            continue
        pid = int(prop.value[0])
        proc = Path("/proc") / str(pid)
        if os.getpgid(pid) != group or b"--hauptfenster" not in (proc / "cmdline").read_bytes().split(b"\0"):
            continue
        parent = (proc / "stat").read_text().rsplit(")", 1)[1].split()[1]
        for sock in (runtime / "versekit").glob("*.sock"):
            if sock.with_suffix(".pid").read_text() == parent:
                return window, sock
    return None


def check(root, lose_socket):
    runtime = root / "runtime"
    runtime.mkdir(mode=0o700)
    profile = root / "profile"
    data = profile / "VerseKit-Daten"
    data.mkdir(parents=True)
    (data / "einstellungen.json").write_text(
        '{"einrichtung_fertig":true,"einrichtung_ohne_spiel":true,"einrichtung_version":5}'
    )
    screen = display.Display()
    app = subprocess.Popen(
        [sys.argv[1], "--appimage-extract-and-run", "--daten", profile],
        start_new_session=True,
        env=dict(os.environ, XDG_RUNTIME_DIR=str(runtime)),
    )
    try:
        deadline = time.monotonic() + 60
        while not (found := main_window(screen, runtime, app.pid)):
            if app.poll() is not None or time.monotonic() >= deadline:
                raise RuntimeError("No visible main window with a running parent overlay")
            time.sleep(0.25)
        window, socket = found
        if lose_socket:
            socket.unlink()
        window.send_event(protocol.event.ClientMessage(
            window=window, client_type=screen.intern_atom("WM_PROTOCOLS"),
            data=(32, [screen.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
        ))
        screen.sync()
        if app.wait(timeout=30) != 0:
            raise RuntimeError(f"AppImage failed with status {app.returncode}")
        # Reap any descendants orphaned when the overlay exited first.
        deadline = time.monotonic() + 10
        while True:
            try:
                if os.waitpid(-1, os.WNOHANG)[0]:
                    continue
            except ChildProcessError:
                break
            if time.monotonic() >= deadline:
                raise RuntimeError("An AppImage descendant survived window close")
            time.sleep(0.1)
        print(f"AppImage and all descendants exited (socket removed: {lose_socket})")
    finally:
        screen.close()
        if app.poll() is None:
            os.killpg(app.pid, signal.SIGKILL)
            app.wait()


# PR_SET_CHILD_SUBREAPER keeps orphaned descendants observable in a CI container.
if ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) != 0:
    raise RuntimeError("Cannot supervise AppImage descendants")
for lost in (False, True):
    with tempfile.TemporaryDirectory() as folder:
        check(Path(folder), lost)
