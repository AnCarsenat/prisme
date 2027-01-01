#!/usr/bin/env python3
"""Assemble the mdBook source for the website (called by site/build.sh).

    stage.py REPO STAGE

Copies site/book/* and docs/**/*.md into STAGE (STAGE/src holds the pages). Links between the
docs stay relative, so mdBook turns them into links between pages. A link that leaves docs/
(../tools/sim/README.md, ../AGENTS.md) would point nowhere on the website: it becomes a link to
the file on GitHub, or, for an image, a copy of the image next to the pages.
"""

import posixpath
import re
import shutil
import sys
from pathlib import Path

GITHUB = "https://github.com/AnCarsenat/prisme"
IMAGE_EXT = {".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp"}

# [text](target) and ![alt](target); the target has no spaces or parentheses in these docs.
LINK = re.compile(r"(!?)\[([^\]]*)\]\(([^)\s]+)\)")
FENCE = re.compile(r"^\s*(```|~~~)")


def rewrite_target(target, doc_rel, repo, src, images):
    """Return the target to use in the staged copy of doc_rel (a path relative to the repo)."""
    if re.match(r"^[a-z][a-z0-9+.-]*:", target) or target.startswith("#"):
        return target  # external (https:, mailto:) or an anchor in the same page
    path, _, frag = target.partition("#")
    resolved = posixpath.normpath(posixpath.join(posixpath.dirname(doc_rel), path))
    if resolved.startswith("../") or resolved == "..":
        raise SystemExit(f"{doc_rel}: link {target!r} leaves the repository")
    if resolved.startswith("docs/") and resolved.endswith(".md"):
        return target  # another page of the book: keep it relative
    suffix = Path(resolved).suffix.lower()
    if suffix in IMAGE_EXT and (repo / resolved).is_file():
        # Copy the image into the book (src/_repo/<path>) and link to the copy.
        dest = src / "_repo" / resolved
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(repo / resolved, dest)
        images.add(resolved)
        staged_doc = posixpath.relpath(doc_rel, "docs")
        rel = posixpath.relpath("_repo/" + resolved, posixpath.dirname(staged_doc) or ".")
        return rel + (("#" + frag) if frag else "")
    if not (repo / resolved).exists():
        raise SystemExit(f"{doc_rel}: link {target!r} points to a missing file {resolved}")
    kind = "tree" if (repo / resolved).is_dir() else "blob"
    return f"{GITHUB}/{kind}/main/{resolved}" + (("#" + frag) if frag else "")


def stage_doc(doc_rel, repo, src, images):
    text = (repo / doc_rel).read_text(encoding="utf-8")
    out, fenced = [], False
    for line in text.splitlines(keepends=True):
        if FENCE.match(line):
            fenced = not fenced
        elif not fenced:
            line = LINK.sub(
                lambda m: f"{m.group(1)}[{m.group(2)}]"
                f"({rewrite_target(m.group(3), doc_rel, repo, src, images)})",
                line,
            )
        out.append(line)
    dest = src / posixpath.relpath(doc_rel, "docs")
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text("".join(out), encoding="utf-8")


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    repo, stage = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    if stage.exists():
        shutil.rmtree(stage)
    src = stage / "src"
    src.mkdir(parents=True)
    book = repo / "site" / "book"
    shutil.copyfile(book / "book.toml", stage / "book.toml")
    shutil.copytree(book / "theme", stage / "theme")
    for name in ("SUMMARY.md", "README.md"):
        shutil.copyfile(book / name, src / name)
    images = set()
    docs = sorted(p.relative_to(repo).as_posix() for p in (repo / "docs").rglob("*.md"))
    for doc in docs:
        stage_doc(doc, repo, src, images)
    # Every page of docs/ must be in the book's table of contents, or it would be unreachable.
    summary = (src / "SUMMARY.md").read_text(encoding="utf-8")
    missing = [d for d in docs if f"]({posixpath.relpath(d, 'docs')})" not in summary]
    if missing:
        raise SystemExit("not in site/book/SUMMARY.md: " + ", ".join(missing))
    print(f"staged {len(docs)} pages and {len(images)} images into {stage}")


if __name__ == "__main__":
    main()
