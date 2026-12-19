"""Smoke-test both public GitHub branches and published release artifacts."""
import hashlib
import json
import os
import posixpath
import re
import time
import urllib.error
import urllib.request
from html.parser import HTMLParser

REPO = "cameronfenton/lithocode"
API = f"https://api.github.com/repos/{REPO}"


def get(url, media="application/vnd.github+json"):
    headers = {"User-Agent": "lithocode-smoke", "Accept": media}
    if url.startswith(API + "/") and os.getenv("GITHUB_TOKEN"):
        headers["Authorization"] = "Bearer " + os.environ["GITHUB_TOKEN"]
    for attempt in range(3):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=35) as r:
                return r.read()
        except urllib.error.URLError:
            if attempt == 2:
                raise
            time.sleep(3 * (attempt + 1))


def api(path):
    return json.loads(get(API + path))


class Rendered(HTMLParser):
    def __init__(self):
        super().__init__()
        self.links, self.images, self.headings = [], [], 0
        self.anchors = set()

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if "id" in values:
            self.anchors.add(values["id"].removeprefix("user-content-"))
        if tag == "a":
            self.links.append(values.get("href", ""))
        elif tag == "img":
            self.images.append(values.get("src", ""))
        elif tag in ("h1", "h2"):
            self.headings += 1


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def check_branch(branch, latest):
    # Pin file reads to the same commit even if another push arrives mid-check.
    expected = os.getenv("GITHUB_SHA") if os.getenv("GITHUB_REF") == "refs/heads/" + branch else None
    sha = expected or api(f"/branches/{branch}?t={int(time.time())}")["commit"]["sha"]
    files = {item["path"] for item in api(f"/git/trees/{sha}?recursive=1")["tree"]}
    raw = f"https://raw.githubusercontent.com/{REPO}/{sha}/"
    icon = get(raw + "vscode/media/lithocode.png")
    require(icon.startswith(b"\x89PNG") and len(icon) > 1000, f"{branch}: broken icon")
    for folder in ("", "vscode/"):
        page = get(API + f"/contents/{folder}README.md?ref={sha}", "application/vnd.github.html+json").decode()
        doc = Rendered()
        doc.feed(page)
        require(doc.headings >= 2 and "Lithocode" in page and "markdown-body" in page, f"{branch}: missing README headings")
        require(any(img.endswith("media/lithocode.png") for img in doc.images), f"{branch}: missing brand")
        for anchor in (h[1:] for h in doc.links if h.startswith("#") and len(h)>1):
            require(anchor in doc.anchors, f"{branch}: missing anchor {anchor}")
        for link in doc.links + doc.images:
            if link.startswith(("https://", "http://", "#", "/")):
                continue
            require(posixpath.normpath(folder + link.split("#")[0]) in files, f"{branch}: missing local file {link}")
        if not folder:
            for ext in ("apk", "vsix"):
                name = f"lithocode-{latest[1:]}.{ext}"
                require(any(h.endswith(f"/releases/download/{latest}/{name}") for h in doc.links), f"{branch}: stale {ext} link")
        print(f"{branch} {sha[:8]} {folder}README.md: {doc.headings} headings, {len(doc.links)} links")


def check_releases():
    tags = {tag["name"]: tag["commit"]["sha"] for tag in api("/tags?per_page=100")}
    latest = api("/releases/latest")["tag_name"]
    for release in api("/releases?per_page=100"):
        if release["draft"] or release["prerelease"]:
            continue
        require(release.get("author", {}).get("login") == "cameronfenton", f"{release['tag_name']}: release author is not cameronfenton")
        tag = release["tag_name"]
        require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag) and tag in tags, f"Missing version tag {tag}")
        raw = f"https://raw.githubusercontent.com/{REPO}/{tags[tag]}/"
        manifest = get(raw + "Cargo.toml").decode()
        require(re.search(r'^version\s*=\s*"' + re.escape(tag[1:]) + '"', manifest, re.M), f"{tag}: Cargo version mismatch")
        assets = {a["name"]: a for a in release["assets"]}
        if tag == latest:
            for ext in ("apk", "vsix"):
                require(f"lithocode-{tag[1:]}.{ext}" in assets, f"{tag}: missing {ext}")
        for name, asset in assets.items():
            if not name.endswith((".apk", ".vsix")):
                continue
            require(name.startswith(f"lithocode-{tag[1:]}."), f"{tag}: wrong artifact name")
            if name.endswith(".vsix"):
                require(json.loads(get(raw+"vscode/package.json"))["version"] == tag[1:], "Extension tag mismatch")
            checksum = get(assets[name+".sha256"]["browser_download_url"]).decode("utf-8-sig").split()[0].lower()
            data = get(asset["browser_download_url"])
            actual = hashlib.sha256(data).hexdigest()
            require(data.startswith(b"PK") and actual == checksum, f"{tag}: invalid {name}")
            if asset.get("digest"):
                require(asset["digest"] == "sha256:"+actual, f"{tag}: GitHub digest mismatch")
            print(f"{tag} {tags[tag][:8]} {name}: SHA-256 verified")
    return latest


if __name__ == "__main__":
    version = check_releases()
    for branch in ("main", "dev"):
        check_branch(branch, version)
