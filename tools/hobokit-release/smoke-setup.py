"""Verify an isolated Inno Setup build made with /DSmokeRoot=<stage>."""

import ctypes
from contextlib import contextmanager
from ctypes import wintypes as w
from hashlib import sha256
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
from threading import Thread
import time
import winreg

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from eigener_desktop import eindeutiger_name, starten


advapi = ctypes.WinDLL("advapi32")
advapi.RegLoadAppKeyW.argtypes = [w.LPCWSTR, ctypes.POINTER(w.HKEY), w.DWORD, w.DWORD, w.DWORD]
advapi.RegLoadAppKeyW.restype = w.LONG

run_key = r"Software\Microsoft\Windows\CurrentVersion\Run"
setup_flags = ("/SP-", "/NORESTART")
quiet_flags = ("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")


@contextmanager
def hive(stage):
    root = w.HKEY()
    error = advapi.RegLoadAppKeyW(str(stage / "setup.hiv"), ctypes.byref(root), winreg.KEY_ALL_ACCESS, 0, 0)
    if error:
        raise ctypes.WinError(error)
    try:
        yield root.value
    finally:
        winreg.CloseKey(root.value)


def registry_value(stage, subkey, name):
    try:
        with hive(stage) as root, winreg.OpenKey(root, subkey) as key:
            return winreg.QueryValueEx(key, name)[0]
    except FileNotFoundError:
        return None


def write_run(stage, command):
    with hive(stage) as root, winreg.CreateKey(root, run_key) as key:
        winreg.SetValueEx(key, "VerseKit", 0, winreg.REG_SZ, command)
        winreg.SetValueEx(key, "Unrelated", 0, winreg.REG_SZ, "keep")


def digests(folder):
    return {path.relative_to(folder): sha256(path.read_bytes()).hexdigest()
            for path in folder.rglob("*") if path.is_file()}


def run(executable, log, environment, *args, succeeds=True, message=None):
    code = starten([str(executable), *quiet_flags, f"/LOG={log}", *args], env=environment)
    assert (code == 0) == succeeds, f"{log}: unexpected exit {code}"
    # Inno's first uninstall process exits before the copy runs usPostUninstall.
    deadline = time.monotonic() + 600
    while True:
        lines = log.read_text(encoding="utf-8-sig", errors="replace")
        if lines.rstrip().endswith("Log closed."):
            break
        assert time.monotonic() < deadline, f"{log}: Inno Setup did not close the log after exit {code}"
        time.sleep(0.5)
    if message:
        assert message in lines, f"{log}: expected {message!r}"
    return lines


def interactive_install(executable, log, settings, environment):
    """Drive the normal wizard on a private desktop and inspect each visible page."""
    user = ctypes.WinDLL("user32", use_last_error=True)
    user.OpenDesktopW.argtypes = [w.LPCWSTR, w.DWORD, w.BOOL, w.DWORD]
    user.OpenDesktopW.restype = w.HANDLE
    user.CloseDesktop.argtypes = [w.HANDLE]
    callback = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    user.EnumDesktopWindows.argtypes = [w.HANDLE, callback, w.LPARAM]
    user.EnumChildWindows.argtypes = [w.HWND, callback, w.LPARAM]
    user.IsWindowVisible.argtypes = [w.HWND]
    user.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, ctypes.c_int]
    user.SendMessageTimeoutW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM,
                                         w.UINT, w.UINT, ctypes.POINTER(ctypes.c_size_t)]
    user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]

    def controls(enumerate_controls, parent):
        windows = []

        @callback
        def remember(window, _):
            if user.IsWindowVisible(window):
                windows.append(window)
            return True

        enumerate_controls(parent, remember, 0)
        return windows

    def caption(window):
        value = ctypes.create_unicode_buffer(1024)
        result = ctypes.c_size_t()
        user.SendMessageTimeoutW(window, 0x000D, len(value), ctypes.addressof(value),
                                 0x0002, 200, ctypes.byref(result))  # WM_GETTEXT, SMTO_ABORTIFHUNG
        return value.value.replace("&", "").strip()

    name = eindeutiger_name()
    codes = []
    command = [str(executable), *setup_flags, f"/LOG={log}", f"/SAVEINF={settings}"]
    worker = Thread(target=lambda: codes.append(starten(command, env=environment, name=name)), daemon=True)
    worker.start()
    desktop = None
    try:
        pages = [
            ("Вас приветствует Мастер установки HoboKit", "Далее", "для текущего пользователя."),
            ("Выбор папки установки", "Далее", ""),
            ("Выберите дополнительные задачи", "Далее", ""),
            ("Всё готово к установке", "Установить", ""),
            ("Завершение Мастера установки HoboKit", "Завершить", ""),
        ]
        for heading, button, detail in pages:
            deadline = time.monotonic() + 600
            seen = set()
            while time.monotonic() < deadline and worker.is_alive():
                if not desktop:
                    desktop = user.OpenDesktopW(name, 0, False, 0x0041)  # ENUMERATE | READOBJECTS
                if desktop:
                    for window in controls(user.EnumDesktopWindows, desktop):
                        name_buffer = ctypes.create_unicode_buffer(256)
                        user.GetClassNameW(window, name_buffer, len(name_buffer))
                        if name_buffer.value != "TWizardForm":
                            continue
                        visible = {label: child for child in controls(user.EnumChildWindows, window)
                                   if (label := caption(child))}
                        seen.update(visible)
                        if heading in visible and button in visible and any(detail in label for label in visible):
                            assert user.PostMessageW(visible[button], 0x00F5, 0, 0), button  # BM_CLICK
                            break
                    else:
                        time.sleep(0.25)
                        continue
                    break
                time.sleep(0.25)
            else:
                raise AssertionError(f"Wizard page missing: {heading!r}. Visible control text: {sorted(seen)}")
        worker.join(timeout=60)
        assert codes == [0], codes
    finally:
        if desktop:
            for window in controls(user.EnumDesktopWindows, desktop):
                user.PostMessageW(window, 0x0010, 0, 0)  # WM_CLOSE, private desktop only
            user.CloseDesktop(desktop)


def newer_file(data, version):
    major, minor, patch, revision = map(int, version.split("."))
    old = struct.pack("<IIII", 0xFEEF04BD, 0x00010000, major << 16 | minor, patch << 16 | revision)
    new = old[:-4] + struct.pack("<I", (patch << 16) | (revision + 1))
    assert data.count(old) == 1, "Fixed file version fixture was not located"
    return data.replace(old, new)


def main(setup, installation_id, payload, stage, logs, file_version):
    setup, payload, stage, logs = (Path(arg).resolve() for arg in (setup, payload, stage, logs))
    assert installation_id.startswith("HoboKit.ReleaseSmoke.")
    assert setup == stage / "SetupSmoke.exe"
    install = stage / "installed"
    profile = stage / "other profile"
    profile.mkdir()
    profile_marker = profile / "user-data.json"
    profile_marker.write_text('{"profile":"keep"}', encoding="utf-8")
    env = {**os.environ, "TEMP": str(stage), "TMP": str(stage)}

    program = install / "HoboKit.exe"
    shortcut = stage / "menu" / "HoboKit.lnk"
    desktop_shortcut = stage / "desktop" / "HoboKit.lnk"
    registration = fr"Software\Microsoft\Windows\CurrentVersion\Uninstall\{installation_id}_is1"
    portable_marker = install / "Intern" / "user-data.json"
    implicit_command = f'"{program}" "--systemstart"'
    expected = digests(payload)
    original = (payload / "HoboKit.exe").read_bytes()
    settings = stage / "setup-settings.inf"

    def log(suffix):
        return logs / f"hobokit-r2-setup-{suffix}.log"

    def assert_installed():
        actual = digests(install)
        for name, digest in expected.items():
            assert actual.get(name) == digest, f"Payload mismatch: {name}"
        assert Path(registry_value(stage, registration, "InstallLocation")) == install
        assert shortcut.is_file() and desktop_shortcut.is_file()
        uninstaller, = install.glob("unins*.exe")
        return uninstaller

    def assert_profiles():
        assert portable_marker.read_text(encoding="utf-8") == '{"portable":"keep"}'
        assert profile_marker.read_text(encoding="utf-8") == '{"profile":"keep"}'

    def assert_uninstalled(expected_run):
        assert all(not (install / name).exists() for name in expected), "Uninstall left the payload"
        assert registry_value(stage, registration, "InstallLocation") is None
        assert not shortcut.exists() and not desktop_shortcut.exists()
        assert registry_value(stage, run_key, "VerseKit") == expected_run
        assert registry_value(stage, run_key, "Unrelated") == "keep"
        assert_profiles()

    interactive_install(setup, log("install"), settings, env)
    raw_settings = settings.read_bytes()
    encoding = "utf-16" if raw_settings.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    assert "Lang=russian" in raw_settings.decode(encoding).splitlines()
    assert "Administrative install mode: No" in log("install").read_text(encoding="utf-8-sig")
    assert_installed()
    shortcut_env = {**env, "HOBOKIT_SMOKE_LINK": str(shortcut)}
    target = subprocess.check_output(
        ["pwsh", "-NoProfile", "-NonInteractive", "-Command",
         "(New-Object -ComObject WScript.Shell).CreateShortcut($env:HOBOKIT_SMOKE_LINK).TargetPath"],
        creationflags=subprocess.CREATE_NO_WINDOW, env=shortcut_env, text=True, encoding="utf-8",
    ).strip()
    assert Path(target) == program, target
    print(f"PASS: five visible Russian wizard pages, per-user install, shortcut target, {len(expected)} ZIP files",
          flush=True)

    portable_marker.parent.mkdir(exist_ok=True)
    portable_marker.write_text('{"portable":"keep"}', encoding="utf-8")
    run(setup, log("reinstall"), env, "/SP-")
    uninstaller = assert_installed()
    assert_profiles()
    print("PASS: reinstall preserved portable and external profile data", flush=True)

    newer = newer_file(original, file_version)
    program.write_bytes(newer)
    before = digests(install)
    run(setup, log("downgrade"), env, "/SP-", succeeds=False, message="более новая версия HoboKit")
    assert digests(install) == before
    assert Path(registry_value(stage, registration, "InstallLocation")) == install and shortcut.is_file()
    print("PASS: older Setup refused the newer fixed PE revision without changing installation", flush=True)

    write_run(stage, implicit_command)
    # A renamed command shell is a real mapped test EXE that needs no game, network, GPU or profile.
    shutil.copyfile(Path(os.environ["SystemRoot"]) / "System32" / "cmd.exe", program)
    with subprocess.Popen([str(program), "/D", "/Q"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL, env=env, creationflags=subprocess.CREATE_NO_WINDOW) as busy:
        try:
            before = digests(install)
            run(setup, log("busy-install"), env, "/SP-", succeeds=False, message="Не удалось получить доступ")
            run(uninstaller, log("busy-uninstall"), env, succeeds=False, message="Uninstall blocked by")
            assert busy.poll() is None, "Setup or Uninstall stopped the test process"
            assert digests(install) == before
            assert Path(registry_value(stage, registration, "InstallLocation")) == install and shortcut.is_file()
            assert registry_value(stage, run_key, "VerseKit") == implicit_command
        finally:
            if busy.poll() is None:
                busy.communicate(b"exit\r\n", timeout=30)
    program.write_bytes(original)
    print("PASS: a mapped EXE blocked both operations and kept the process, registration and shortcut", flush=True)

    commands = [
        ("other-path", f'"{install}-other\\HoboKit.exe" "--systemstart"', False),
        ("other-exe", f'"{install / "HoboKit-extra.exe"}" "--systemstart"', False),
        ("other-profile", f'"{program}" "--daten" "{profile}" "--systemstart"', False),
        ("other-flag", f'"{program}" --systemstart-extra', False),
        ("missing-separator", f'"{program}""--systemstart"', False),
        ("standard", implicit_command, True),
        ("different-case", f'"{str(program).swapcase()}"\t  --systemstart\t ', True),
        ("legacy-path", f'"{install.as_posix()}/./HoboKit.exe"', True),
    ]
    for index, (case, command, own) in enumerate(commands):
        if index:
            run(setup, log(f"install-{case}"), env, "/SP-")
            uninstaller = assert_installed()
        write_run(stage, command)
        run(uninstaller, log(f"uninstall-{case}"), env)
        assert_uninstalled(None if own else command)
    print("PASS: uninstall removed its default-profile commands across path variants and preserved other commands",
          flush=True)


if __name__ == "__main__":
    main(*sys.argv[1:])
