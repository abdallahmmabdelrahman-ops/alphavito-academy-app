# usage: check_update_file.py <folder with latest.json and *-update.exe> <published setup.exe> <published latest.json>
import base64, hashlib, json, os, sys, glob
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
d, setup, old = sys.argv[1:4]
key = base64.b64decode(base64.b64decode(os.environ["PUBKEY"]).decode().splitlines()[1])
pub = Ed25519PublicKey.from_public_bytes(key[10:])
def ok(data, sig):
    lines = base64.b64decode(sig).decode().splitlines(); raw = base64.b64decode(lines[1])
    assert raw[2:10] == key[2:10], "other key id"
    pub.verify(raw[10:], hashlib.blake2b(data).digest() if raw[:2] == b"ED" else data)
    pub.verify(base64.b64decode(lines[3]), raw[10:] + lines[2][len("trusted comment: "):].encode())
    return lines[2]
exe = open(glob.glob(d + "/*-update.exe")[0], "rb").read(); s = open(setup, "rb").read()
new = json.load(open(d + "/latest.json", encoding="utf-8-sig")); was = json.load(open(old, encoding="utf-8-sig"))
print("published setup signature:", ok(s, was["platforms"]["windows-x86_64"]["signature"]))
for k, v in new["platforms"].items():
    if k.startswith("windows"): print(k, v["url"], "|", ok(exe, v["signature"]))
    else: assert v == was["platforms"][k], k; print(k, "unchanged")
assert set(new["platforms"]) == set(was["platforms"]) and all(new[k] == was[k] for k in ("version", "notes", "pub_date"))
assert s in exe; print("holds the published setup unchanged;", len(exe), "bytes, sha256", hashlib.sha256(exe).hexdigest())
