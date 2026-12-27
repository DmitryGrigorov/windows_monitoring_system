#!/usr/bin/python3
"""Pull the latest signed WMS release. Never execute release assets."""
import hashlib
import html
import json
import os
from pathlib import Path
import re
import tempfile
import urllib.request
from urllib.parse import urlsplit

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec, utils

REPO = "DmitryGrigorov/windows_monitoring_system"
API = f"https://api.github.com/repos/{REPO}/releases/latest"
ROOT = Path("/var/www/wms-updates/v2")
KEY = Path(__file__).with_name("update-key-v2.hex")
APP = "windows-monitoring-system/stable/windows-x64"
MAX = 64 * 1024 * 1024


def require(ok, message):
    if not ok:
        raise ValueError(message)


def version(s):
    require(re.fullmatch(r"(?:0|[1-9][0-9]{0,9})(?:\.(?:0|[1-9][0-9]{0,9})){2}", s), "invalid version")
    parts = tuple(map(int, s.split(".")))
    require(max(parts) < 2**32 and parts >= (0, 3, 30), "invalid version range")
    return parts


class Redirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        dest = urlsplit(newurl)
        require(dest.scheme == "https" and dest.netloc in {
            "github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"
        }, "unexpected download host")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def get(url, limit):
    req = urllib.request.Request(url, headers={"User-Agent": "WMS-stable-mirror", "Cache-Control": "no-cache"})
    with urllib.request.build_opener(Redirect()).open(req, timeout=30) as resp:
        require(resp.status == 200, "unexpected HTTP status")
        data = resp.read(limit + 1)
    require(0 < len(data) <= limit, "download too large or empty")
    return data


def verify(raw, key):
    require(len(raw) <= 16384, "manifest too large")
    doc = json.loads(raw)
    require(set(doc) == {"payload", "signature"}, "invalid envelope")
    payload = doc["payload"].encode()
    require(re.fullmatch("[a-fA-F0-9]{128}", doc["signature"]), "invalid signature encoding")
    sig = bytes.fromhex(doc["signature"])
    der = utils.encode_dss_signature(int.from_bytes(sig[:32], "big"), int.from_bytes(sig[32:], "big"))
    key.verify(der, payload, ec.ECDSA(hashes.SHA256()))
    m = json.loads(payload)
    require(set(m) == {"app", "version", "size", "sha256", "notes"} and m["app"] == APP, "wrong application")
    version(m["version"])
    require(type(m["size"]) is int and 0 < m["size"] <= MAX, "invalid size")
    require(re.fullmatch("[0-9A-Fa-f]{64}", m["sha256"]) and isinstance(m["notes"], str), "invalid metadata")
    return m


def digest(blob):
    return hashlib.sha256(blob).hexdigest()


def write(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        tmp = Path(f.name)
        try:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
            tmp.chmod(0o644)
            os.replace(tmp, path)
        finally:
            tmp.unlink(missing_ok=True)


def sync(root, key, fetch=get):
    release = json.loads(fetch(API, 2 * 1024 * 1024))
    require(release["draft"] is False and release["prerelease"] is False, "not stable")
    tag = release["tag_name"]
    if tag == "v0.3.29":
        return
    require(tag.startswith("v"), "invalid tag")
    v = tag[1:]
    number = version(v)
    manifest = root / "stable.json"
    old = manifest.read_bytes() if manifest.exists() else None
    name = f"WindowsMonitoringSystem-{v}-portable.exe"
    exe = root / name
    page = root / f"notes-{v}.html"
    if old is not None:
        previous = verify(old, key)
        current = version(previous["version"])
        require(number >= current, "downgrade refused")
        if number == current and exe.is_file() and page.is_file():
            require(exe.stat().st_size == previous["size"] and digest(exe.read_bytes()) == previous["sha256"].lower(),
                    "local file mismatch")
            return
    assets = {a["name"]: a for a in release["assets"] if a["state"] == "uploaded"}
    if "wms-stable.json" not in assets:
        print("Waiting for signature", tag)
        return
    base = f"https://github.com/{REPO}/releases/download/{tag}/"
    raw = fetch(base + "wms-stable.json", 16384)
    m = verify(raw, key)
    require(m["version"] == v, "manifest tag mismatch")
    sha = m["sha256"].lower()
    require(assets[name]["size"] == m["size"] and assets[name]["digest"] == "sha256:" + sha, "asset mismatch")
    if old is not None and number == current:
        require(previous == m, "version already used")
    data = fetch(base + name, m["size"])
    require(len(data) == m["size"] and digest(data) == sha, "binary mismatch")
    if exe.exists():
        require(digest(exe.read_bytes()) == sha, "refusing to overwrite an existing version")
    else:
        write(exe, data)
    title = f"Windows Monitoring System {v}"
    notes = html.escape(m["notes"])
    write(page, f"""<!doctype html><html lang="ru"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title><style>body{{color-scheme:light dark;background:Canvas;color:CanvasText;max-width:44rem;
margin:8vh auto;padding:1rem;font:1rem/1.6 system-ui;overflow-wrap:anywhere}}p{{white-space:pre-line}}</style>
<h1>{title}</h1><p>{notes}</p>
<a href="https://github.com/{REPO}/releases/tag/{tag}">Описание на GitHub</a> ·
<a href="{name}" download>Скачать portable для Windows x64</a><p>SHA-256<br><code>{sha}</code></p></html>""".encode())
    if old is not None and number > current:
        write(root / ".previous.json", old)
    write(manifest, raw)
    print("Published", v, sha)


if __name__ == "__main__":
    public = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), bytes.fromhex(KEY.read_text().strip()))
    sync(ROOT, public)
