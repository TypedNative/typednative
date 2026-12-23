"""Manage only the PATH entry owned by this installation."""
import os
from pathlib import Path
import shlex
import stat
import tempfile


def windows_value(value, directory, remove):
    if ";" in directory or "%" in directory:
        raise ValueError("Windows SDK path cannot contain ';' or '%'")
    parts = value.split(";") if value else []
    if remove:
        if directory in parts:
            parts.remove(directory)
    elif not any(os.path.normcase(p.strip('"')) == os.path.normcase(directory) for p in parts):
        parts.insert(0, directory)
    return ";".join(parts)


def windows_path(directory, remove):
    import ctypes
    import winreg
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment", 0,
                        winreg.KEY_QUERY_VALUE | winreg.KEY_SET_VALUE) as key:
        try:
            old, kind = winreg.QueryValueEx(key, "Path")
        except FileNotFoundError:
            old, kind = "", winreg.REG_EXPAND_SZ
        if kind not in (winreg.REG_SZ, winreg.REG_EXPAND_SZ):
            raise ValueError("unsupported user PATH type")
        new = windows_value(old, directory, remove)
        if old == new:
            return False
        if new:
            winreg.SetValueEx(key, "Path", 0, kind, new)
        else:
            winreg.DeleteValue(key, "Path")
    ctypes.windll.user32.SendMessageTimeoutW(0xffff, 0x1a, 0, "Environment", 2, 1500, None)
    return True


def shell_path(profile, directory, remove):
    if ":" in directory or "\n" in directory or "\r" in directory:
        raise ValueError("unsupported SDK path")
    if profile.is_symlink() or (profile.exists() and not profile.is_file()):
        raise ValueError(f"expected a regular shell profile: {profile}")
    old = profile.read_bytes() if profile.exists() else b""
    quoted = shlex.quote(directory)
    block = (f'\n# TypedNative SDK\ncase ":$PATH:" in\n'
             f'  *:{quoted}:*) ;;\n  *) export PATH={quoted}:"$PATH" ;;\nesac\n').encode()
    if remove:
        new = old.replace(block, b"", 1)
    else:
        new = old if block in old else old + block
    if old == new:
        return False
    mode = stat.S_IMODE(profile.stat().st_mode) if profile.exists() else 0o600
    with tempfile.NamedTemporaryFile(dir=profile.parent, delete=False) as f:
        tmp = Path(f.name)
        f.write(new)
    try:
        tmp.chmod(mode)
        tmp.replace(profile)
    finally:
        tmp.unlink(missing_ok=True)
    return True


def edit(directory, remove=False):
    if os.name == "nt":
        return windows_path(str(directory), remove)
    return shell_path(Path.home() / ".profile", str(directory), remove)
