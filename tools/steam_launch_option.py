#!/usr/bin/env python3
"""BL2_MMO fork (decision 2026-12-14-16): Steam's own launch-option picker for Borderlands 2.

AI-assisted (Claude Code).

Steam shows its "Select launch option" dialog when an app's info lists more than one launch entry for the
player's OS. This adds a second Windows entry to Borderlands 2 (app 49520) in Steam's local app info cache,
`<Steam>/appcache/appinfo.vdf`, that runs `BL2_MMO/Borderlands2.exe` inside the game's install folder. The
original entry and the original game's files are left as they are.

Usage (Steam must be fully exited: it rewrites the file when it closes):

    python tools/steam_launch_option.py apply  "C:/Program Files (x86)/Steam/appcache/appinfo.vdf"
    python tools/steam_launch_option.py remove "C:/Program Files (x86)/Steam/appcache/appinfo.vdf"
    python tools/steam_launch_option.py show   "C:/Program Files (x86)/Steam/appcache/appinfo.vdf"

`apply` and `remove` write `appinfo.vdf.bl2mmo-backup` next to the file first (once; an existing backup is kept).

The file: version 29 (magic 0x07564429), then the universe, then the offset of a string table that the keys of
every app's binary key-value data index. Each app: its id, its size, a 60-byte header (info state, last update,
PICS token, the SHA-1 of the app's text form, the change number, the SHA-1 of its binary key-value data), then
that binary data. Only the binary SHA-1 is recomputed (`sha1` of the new binary data; checked to match for every
app of an unmodified file). The text SHA-1 and the change number are kept, so Steam does not take the entry for a
newer server copy. When the game's app info changes on Steam's side, Steam replaces the entry and this has to be
applied again. UNVERIFIED beyond the maintainer's own Steam client (December 2026).
"""

import hashlib
import shutil
import struct
import sys
from pathlib import Path

APP_ID = 49520
MAGIC = 0x07564429
HEADER = 4 + 4 + 8 + 20 + 4 + 20
BINARY_SHA1 = slice(40, 60)
ENTRY = [
    (1, "executable", "BL2_MMO\\Borderlands2.exe"),
    (1, "description", "Play BL2_MMO"),
    (1, "type", "option1"),
    (0, "config", [(1, "oslist", "windows")]),
]


class AppInfo:
    """A parsed `appinfo.vdf`; `dump()` gives the same bytes back when nothing was changed."""

    def __init__(self, data: bytes):
        self.magic, self.universe = struct.unpack_from("<II", data, 0)
        if self.magic != MAGIC:
            raise SystemExit(f"not an appinfo.vdf of version 29 (magic {self.magic:#x})")
        (table,) = struct.unpack_from("<q", data, 8)
        (count,) = struct.unpack_from("<I", data, table)
        p = table + 4
        self.strings = []
        for _ in range(count):
            end = data.index(b"\0", p)
            self.strings.append(data[p:end].decode("utf-8", "surrogateescape"))
            p = end + 1
        self.apps = []
        p = 16
        while True:
            (app,) = struct.unpack_from("<I", data, p)
            if app == 0:
                break
            (size,) = struct.unpack_from("<I", data, p + 4)
            body = data[p + 8 : p + 8 + size]
            kv, used = self._read(body[HEADER:], 0)
            if used != size - HEADER:
                raise SystemExit(f"app {app}: its key-value data did not read to its end")
            self.apps.append([app, body[:HEADER], kv])
            p += 8 + size

    def _read(self, b: bytes, p: int):
        out = []
        while True:
            kind = b[p]
            p += 1
            if kind == 8:
                return out, p
            (k,) = struct.unpack_from("<I", b, p)
            p += 4
            if kind == 0:
                value, p = self._read(b, p)
            elif kind == 1:
                end = b.index(b"\0", p)
                value, p = b[p:end].decode("utf-8", "surrogateescape"), end + 1
            elif kind in (2, 3):
                (value,) = struct.unpack_from("<i" if kind == 2 else "<f", b, p)
                p += 4
            elif kind == 7:
                (value,) = struct.unpack_from("<Q", b, p)
                p += 8
            else:
                raise SystemExit(f"unknown key-value type {kind}")
            out.append((kind, self.strings[k], value))

    def _key(self, key: str) -> int:
        try:
            return self.strings.index(key)
        except ValueError:
            self.strings.append(key)
            return len(self.strings) - 1

    def write_kv(self, kv) -> bytes:
        out = bytearray()
        for kind, key, value in kv:
            out.append(kind)
            out += struct.pack("<I", self._key(key))
            if kind == 0:
                out += self.write_kv(value)
            elif kind == 1:
                out += value.encode("utf-8", "surrogateescape") + b"\0"
            elif kind == 2:
                out += struct.pack("<i", value)
            elif kind == 3:
                out += struct.pack("<f", value)
            elif kind == 7:
                out += struct.pack("<Q", value)
        out.append(8)
        return bytes(out)

    def dump(self) -> bytes:
        body = bytearray()
        for app, header, kv in self.apps:
            kvb = self.write_kv(kv)
            body += struct.pack("<II", app, len(header) + len(kvb)) + header + kvb
        body += struct.pack("<I", 0)
        table = bytearray(struct.pack("<I", len(self.strings)))
        for s in self.strings:
            table += s.encode("utf-8", "surrogateescape") + b"\0"
        return struct.pack("<IIq", self.magic, self.universe, 16 + len(body)) + bytes(body) + bytes(table)


def child(kv, key):
    for kind, k, v in kv:
        if k.lower() == key.lower():
            return v
    return None


def launch_list(info: AppInfo):
    for i, (app, header, kv) in enumerate(info.apps):
        if app == APP_ID:
            config = child(child(kv, "appinfo") or [], "config") or []
            launch = child(config, "launch")
            if launch is None:
                raise SystemExit("Borderlands 2's app info has no launch list")
            return i, launch
    raise SystemExit(f"app {APP_ID} (Borderlands 2) is not in this appinfo.vdf: start the game once in Steam first")


def ours(entry) -> bool:
    kind, _, value = entry
    return kind == 0 and child(value, "executable") == ENTRY[0][2]


def change(path: Path, add: bool) -> None:
    data = path.read_bytes()
    info = AppInfo(data)
    if info.dump() != data:
        raise SystemExit("this appinfo.vdf does not write back byte for byte; nothing changed")
    i, launch = launch_list(info)
    launch[:] = [e for e in launch if not ours(e)]
    if add:
        # Launch entries are keyed "0", "1", ...: the next free number.
        numbers = [int(k) for _, k, _ in launch if k.isdigit()]
        launch.append((0, str(max(numbers, default=-1) + 1), ENTRY))
    app, header, kv = info.apps[i]
    header = bytearray(header)
    header[BINARY_SHA1] = hashlib.sha1(info.write_kv(kv)).digest()
    info.apps[i] = [app, bytes(header), kv]
    out = info.dump()
    check = AppInfo(out)
    for a, h, k in check.apps:
        if hashlib.sha1(check.write_kv(k)).digest() != h[BINARY_SHA1]:
            raise SystemExit(f"app {a}: its checksum does not match after the change; nothing written")
    backup = path.with_name(path.name + ".bl2mmo-backup")
    if not backup.exists():
        shutil.copy2(path, backup)
    path.write_bytes(out)
    print(f"{'added' if add else 'removed'} the BL2_MMO launch option ({len(check.apps)} apps); backup {backup}")


def show(path: Path) -> None:
    _, launch = launch_list(AppInfo(path.read_bytes()))
    for kind, key, value in launch:
        if kind == 0:
            os = child(child(value, "config") or [], "oslist") or "any"
            print(f"{key}: {child(value, 'description') or ''} -> {child(value, 'executable')} ({os})")


def main(argv) -> int:
    if len(argv) != 3 or argv[1] not in ("apply", "remove", "show"):
        print(__doc__)
        return 2
    path = Path(argv[2])
    if argv[1] == "show":
        show(path)
    else:
        change(path, argv[1] == "apply")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
