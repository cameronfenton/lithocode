"""Offline checks for the repository guides and their locally stored assets."""
from pathlib import Path
import re
import struct

ROOT = Path(__file__).resolve().parents[1]


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def check_guide(name):
    guide = ROOT / name
    text = guide.read_text(encoding="utf-8")
    require(text.count("<details>") == text.count("</details>"), f"{name}: unclosed details")
    links = re.findall(r"\]\(([^)]+)\)", text)
    for tag in re.findall(r"<img\b[^>]*>", text):
        require(re.search(r'\balt="[^"]*\w[^"]*"', tag), f"{name}: missing image description")
        links.extend(re.findall(r'\bsrc="([^"]+)"', tag))
    require("![](" not in text, f"{name}: empty Markdown image description")
    for link in links:
        if link.startswith("https://"):
            continue
        filename, _, fragment = link.partition("#")
        target = (guide.parent / filename).resolve() if filename else guide
        require(target.is_relative_to(ROOT) and target.is_file(), f"{name}: broken link {link}")
        if fragment:
            headings = re.findall(r"^#+ (.+)$", target.read_text(encoding="utf-8"), re.M)
            anchors = [re.sub(r"[^\w -]", "", h.lower()).replace(" ", "-") for h in headings]
            require(fragment in anchors, f"{name}: broken section {link}")


if __name__ == "__main__":
    for doc in ("README.md", "vscode/README.md", "CONTRIBUTING.md", "SECURITY.md", "ROADMAP.md", "PROGRESS.md"):
        check_guide(doc)
    preview = (ROOT / "docs/assets/social-preview.png").read_bytes()
    require(preview.startswith(b"\x89PNG\r\n\x1a\n") and len(preview) < 1_000_000, "Invalid preview PNG")
    require(struct.unpack(">II", preview[16:24]) == (1280, 640), "Expected a 1280 x 640 preview")
    print("Guide links, image descriptions and social preview passed")
