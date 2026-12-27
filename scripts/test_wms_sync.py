import json
from pathlib import Path
import tempfile
import unittest

from cryptography.exceptions import InvalidSignature
from wms_sync import APP, digest, ec, hashes, sync, utils


class MirrorTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.private = ec.generate_private_key(ec.SECP256R1())
        self.public = self.private.public_key()
        self.channel = self.root / "stable.json"
        self.data = b"example"
        self.release("0.3.30")
        self.run_sync()
        self.previous = self.channel.read_bytes()
        self.release("0.3.31")

    def release(self, v):
        self.v = v
        self.name = f"WindowsMonitoringSystem-{v}-portable.exe"
        base = {"app": APP, "size": len(self.data), "version": v, "sha256": digest(self.data), "notes": "<script>"}
        payload = json.dumps(base)
        der = self.private.sign(payload.encode(), ec.ECDSA(hashes.SHA256()))
        r, s = utils.decode_dss_signature(der)
        self.raw = json.dumps({"payload": payload, "signature": f"{r:064x}{s:064x}"}).encode()
        self.assets = [{"name": "wms-stable.json", "state": "uploaded"},
                       {"name": self.name, "state": "uploaded", "size": len(self.data),
                        "digest": "sha256:" + digest(self.data)}]

    def fetch(self, url, limit):
        if url.endswith("/latest"):
            return json.dumps({"tag_name": "v" + self.v, "draft": False, "prerelease": False,
                               "assets": self.assets}).encode()
        if url.endswith("wms-stable.json"):
            return self.raw
        self.assertTrue(url.endswith(self.name))
        return self.data

    def run_sync(self):
        sync(self.root, self.public, self.fetch)

    def test_roundtrip(self):
        self.run_sync()
        self.run_sync()
        self.assertEqual(self.previous, (self.root / ".previous.json").read_bytes())
        self.assertEqual(self.raw, self.channel.read_bytes())
        self.assertIn("&lt;script&gt;", (self.root / "notes-0.3.31.html").read_text())
        self.release("0.3.30")
        with self.assertRaises(ValueError):
            self.run_sync()

    def test_unchanged(self):
        self.raw = self.raw.replace(b"script", b"changed")
        with self.assertRaises(InvalidSignature):
            self.run_sync()
        self.release("0.3.31")
        self.data = b"changed"
        with self.assertRaises(ValueError):
            self.run_sync()
        self.assets = []
        self.run_sync()
        self.assertEqual(self.previous, self.channel.read_bytes())
        self.assertFalse((self.root / self.name).exists())


if __name__ == "__main__":
    unittest.main()
