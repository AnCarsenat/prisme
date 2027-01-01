#!/usr/bin/env python3
"""Check every link inside the built website (called by site/build.sh).

    check_links.py SITE_DIR [BASE_PATH]

For each HTML file: every local href and src must name a file of the site, and every #fragment
an id in the page it names. External links (https:, mailto:) are not fetched. BASE_PATH is the
path the site is served under (/prisme/ on GitHub Pages), for root-relative links. Exits 1 on
any broken link.
"""

import sys
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urljoin, urlsplit

# mdBook's print.html repeats every page, with links rewritten for one long page.
SKIP = {"print.html"}


class Page(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.ids, self.links, self.base = set(), [], None

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        for key in ("id", "name"):
            if a.get(key) and (key == "id" or tag == "a"):
                self.ids.add(a[key])
        if tag == "base" and a.get("href"):
            self.base = a["href"]
        for key in ("href", "src"):
            if a.get(key) is not None and tag not in ("base",):
                self.links.append((tag, a[key]))


def parse(path, cache):
    if path not in cache:
        page = Page()
        page.feed(path.read_text(encoding="utf-8", errors="replace"))
        cache[path] = page
    return cache[path]


def main():
    if len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    root = Path(sys.argv[1]).resolve()
    base_path = sys.argv[2] if len(sys.argv) == 3 else "/"
    cache, broken, checked = {}, [], 0
    for html in sorted(root.rglob("*.html")):
        if html.name in SKIP:
            continue
        page = parse(html, cache)
        page_url = "/" + html.relative_to(root).as_posix()
        base = page.base or page_url
        if page.base and page.base.startswith(base_path):
            base = "/" + page.base[len(base_path):]
        for tag, link in page.links:
            if link == "" or link.startswith(("http://", "https://", "mailto:", "data:", "javascript:")):
                continue
            checked += 1
            url = urljoin(urljoin(page_url, base), link) if not link.startswith("#") else page_url + link
            parts = urlsplit(url)
            path = unquote(parts.path)
            if path.startswith(base_path):
                path = "/" + path[len(base_path):]
            target = root / path.lstrip("/")
            if path.endswith("/") or target.is_dir():
                target = target / "index.html"
            where = f"{html.relative_to(root)}: {link}"
            if not target.is_file():
                broken.append(f"{where} (no file {target.relative_to(root) if target.is_relative_to(root) else target})")
                continue
            if target.suffix == ".md":
                broken.append(f"{where} (a .md file: an unconverted link)")
            frag = unquote(parts.fragment)
            if frag and target.suffix == ".html" and target.name not in SKIP:
                if frag not in parse(target, cache).ids:
                    broken.append(f"{where} (no id {frag!r} in {target.relative_to(root)})")
    for b in broken:
        print("broken:", b)
    print(f"checked {checked} local links: {len(broken)} broken")
    sys.exit(1 if broken else 0)


if __name__ == "__main__":
    main()
