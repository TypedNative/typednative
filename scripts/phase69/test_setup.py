"""Exercise the real Windows setup dialogs on an interactive desktop with rehearsal inputs."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import subprocess
import tempfile
import time

user = c.WinDLL("user32", use_last_error=True)
visit = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.GetDlgItem.restype = w.HWND
user.GetDlgItem.argtypes = [w.HWND, c.c_int]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
user.IsWindowVisible.argtypes = [w.HWND]
user.IsWindow.argtypes = [w.HWND]


def text(hwnd):
    buf = c.create_unicode_buffer(2048)
    user.GetWindowTextW(hwnd, buf, len(buf))
    return buf.value


def click(proc, button, expected, before_click=None):
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"setup exited with {proc.returncode} before {expected}")
        dialogs = []

        @visit
        def scan(hwnd, _):
            pid = w.DWORD()
            user.GetWindowThreadProcessId(hwnd, c.byref(pid))
            if proc.pid == pid.value and user.IsWindowVisible(hwnd) and text(hwnd) in (
                    "TypedNative SDK Setup", "TypedNative SDK"):
                dialogs.append(hwnd)
            return True

        user.EnumWindows(scan, 0)
        for hwnd in dialogs:
            control = user.GetDlgItem(hwnd, button)
            labels = []

            @visit
            def collect(child, _):
                labels.append(text(child))
                return True

            user.EnumChildWindows(w.HWND(hwnd), collect, 0)
            if not control and button == 1 and text(hwnd) == "TypedNative SDK":
                # A single OK button can have IDCANCEL on Windows.
                control = user.GetDlgItem(hwnd, 2)
            if not control:
                continue
            label = text(control) if text(hwnd).endswith("Setup") else " ".join(labels)
            if expected not in label:
                if "failed" in label:
                    raise RuntimeError(label)
                continue
            if button == 101:  # Observe a real progress stage without clicking the static text.
                if user.GetDlgItem(hwnd, 1):
                    continue
                return
            if before_click:
                before_click()
            if not user.PostMessageW(control, 0xF5, 0, 0):  # BM_CLICK
                raise c.WinError(c.get_last_error())
            # BM_CLICK is queued. Never send the next action to a stale dialog.
            while user.IsWindow(hwnd):
                if time.monotonic() >= deadline:
                    raise TimeoutError(f"dialog did not close after {expected}")
                time.sleep(0.01)
            return
        time.sleep(0.05)
    raise TimeoutError(f"waiting for {expected}")


def check(installer, release, root):
    prefix = root / "test profile"
    env = {k: v for k, v in os.environ.items() if not k.startswith("TN_")}
    env.update(PATH=str(Path(env["SYSTEMROOT"]) / "System32"), TEMP=str(root), TMP=str(root),
               LOCALAPPDATA=str(root), PROGRAMFILES=str(root), TN_DAEMON="0")
    args = [installer, "--gui", "--offline", release, "--prefix", prefix, "--no-path"]

    def run(command, clicks, status=0, console=False):
        proc = subprocess.Popen(command, env=env, cwd=root,
                                creationflags=subprocess.CREATE_NEW_CONSOLE if console else 0)
        try:
            for step in clicks:
                click(proc, *step)
            if proc.wait(timeout=15) != status:
                raise RuntimeError(f"exit code {proc.returncode}")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()

    run([installer], [(2, "Cancel")], console=True)
    if (root / "TypedNative").exists():
        raise RuntimeError("cancel created the default installation")
    missing = [str(root / "missing") if arg == release else arg for arg in args]
    run(missing, [(1, "Install"), (4, "offline folder"), (2, "Setup failed")], status=2)
    if prefix.exists():
        raise RuntimeError("failed verification activated an SDK")
    # Simulate a second installer holding the lock, then retry in the same process.
    lock = root / ".test profile.install-lock"
    lock.mkdir()
    run(args, [(1, "Install"), (4, "installer lock", lock.rmdir), (101, "SDK"), (1, "SDK ready")])
    cli = root / "Programs/Microsoft VS Code/bin/code.cmd"
    cli.parent.mkdir(parents=True)
    called = root / "called"
    cli.write_text('@echo invoked > "%LOCALAPPDATA%\\called"\n@exit /b 1\n')
    run(args, [(1, "Update"), (7, "Install the signed"), (1, "SDK ready")])
    if called.exists():
        raise RuntimeError("Code ran without permission")
    run(args, [(1, "Update"), (6, "Install the signed"), (1, "Could not confirm")])
    if not called.exists():
        raise RuntimeError("Code did not receive the verified extension")
    cli.write_text('@echo typednative.typednative@0.0.1\\n')
    run(args, [(1, "Update"), (6, "Install the signed"), (1, "Could not confirm")])
    cli.write_text('@if "%~1"=="--install-extension" exit /b 0\n'
                   '@echo typednative.typednative@0.1.0\n')
    run(args, [(1, "Update"), (6, "Install the signed"), (1, "SDK and extension ready")])
    run(args, [(100, "Uninstall"), (7, "Remove all")])
    version = subprocess.check_output([prefix / "sdk/bin/tn.exe", "--version"], cwd=root, env=env)
    if version.strip() != b"tn 0.0.2":
        raise RuntimeError(version)
    run(args, [(100, "Uninstall"), (6, "Remove all"), (1, "was removed")])
    if prefix.exists():
        raise RuntimeError("installation left behind")
    print("Explorer launch, cancel, retry, progress, offline install, update, optional VSIX and removal passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installer", type=Path)
    parser.add_argument("release", type=Path)
    opts = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="tn-setup-") as tmp:
        check(opts.installer.resolve(strict=True), opts.release.resolve(strict=True), Path(tmp))
