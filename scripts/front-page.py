#!/usr/bin/env python3
# SPDX-License-Identifier: MIT

"""Usage: front-page.py <site>

Writes the front page of the site into the directory <site>, with a card for every demo that
was built into it. Run it from the root of the repository: a demo's card shows the title of its
`index.html`, the description of its `Cargo.toml`, and its `thumbnail.jpg`, `.png`, or `.webp`.
"""

import html
import os
import pathlib
import re
import shutil
import sys
import tomllib

STYLE = """
:root {
    color-scheme: light dark;
    --page: #ffffff;
    --text: #16181d;
    --muted: #5c6370;
    --line: #d9dce3;
    --accent: #2379f4;
}
@media (prefers-color-scheme: dark) {
    :root {
        --page: #111215;
        --text: #f1f2f5;
        --muted: #9a9fab;
        --line: #2c2e35;
        --accent: #6cb4ff;
    }
}
* { box-sizing: border-box; }
body {
    margin: 0 auto; max-width: 1168px; padding: 56px 24px 40px;
    background: var(--page); color: var(--text);
    font: 16px/1.5 system-ui, -apple-system, "Segoe UI", sans-serif;
}
h1 { margin: 0; font-size: 32px; line-height: 1.2; }
header p { margin: 8px 0 0; color: var(--muted); max-width: 60ch; }
a { color: var(--accent); }
.demos {
    list-style: none; margin: 40px 0 0; padding: 0;
    display: grid; gap: 32px 24px;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr));
}
.demos a { display: block; color: inherit; text-decoration: none; border-radius: 8px; }
.demos a:focus-visible { outline: 2px solid var(--accent); outline-offset: 4px; }
.demos .picture { display: block; position: relative; }
.demos img, .demos .blank {
    display: block; width: 100%; height: auto; aspect-ratio: 16 / 10; object-fit: cover; object-position: top;
    border-radius: 8px; border: 1px solid var(--line); background: var(--line);
}
.demos a:hover img, .demos a:hover .blank { border-color: var(--accent); }
/* The button on the picture, which says that the card opens the demo. */
.demos .run {
    position: absolute; left: 12px; bottom: 12px; display: flex; align-items: center; gap: 8px;
    padding: 7px 14px 7px 12px; border-radius: 6px;
    background: #2379f4; color: #ffffff; font-size: 14px; font-weight: 600; line-height: 1.2;
    box-shadow: 0 1px 4px #00000066;
}
.demos .run svg { width: 10px; height: 12px; fill: currentColor; }
.demos a:hover .run { background: #3d8bff; }
.demos h2 { margin: 12px 0 0; font-size: 18px; line-height: 1.3; }
.demos a:hover h2 { text-decoration: underline; }
.demos p { margin: 4px 0 0; color: var(--muted); font-size: 15px; }
footer { margin-top: 56px; padding-top: 16px; border-top: 1px solid var(--line); font-size: 14px; }
"""


def card(site: pathlib.Path, demo: str) -> str:
    page = (site / demo / "index.html").read_text(encoding="utf-8")
    title = re.search(r"<title>(.*?)</title>", page, re.DOTALL)
    name = html.unescape(title.group(1)).strip() if title else demo
    with open(pathlib.Path(demo) / "Cargo.toml", "rb") as manifest:
        description = tomllib.load(manifest).get("package", {}).get("description", "")
    picture = '<span class="blank"></span>'
    for thumbnail in sorted(pathlib.Path(demo).glob("thumbnail.*")):
        if thumbnail.suffix in (".jpg", ".png", ".webp"):
            shutil.copy(thumbnail, site / demo / thumbnail.name)
            picture = f'<img src="{html.escape(demo)}/{thumbnail.name}" alt="" loading="lazy">'
            break
    text = f"<p>{html.escape(description)}</p>" if description else ""
    run = '<span class="run"><svg viewBox="0 0 10 12" aria-hidden="true"><path d="M0 0l10 6-10 6z"/></svg>Run demo</span>'
    return (
        f'<li><a href="{html.escape(demo)}/"><span class="picture">{picture}{run}</span>'
        f"<h2>{html.escape(name)}</h2>{text}</a></li>"
    )


def main() -> None:
    site = pathlib.Path(sys.argv[1])
    demos = sorted(page.parent.name for page in site.glob("*/index.html"))
    cards = "\n".join(card(site, demo) for demo in demos)
    repository = os.environ.get("GITHUB_REPOSITORY")
    footer = (
        f'<footer><a href="https://github.com/{html.escape(repository)}">Source on GitHub</a></footer>'
        if repository
        else ""
    )
    (site / "index.html").write_text(
        f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Slint Demos</title>
<style>{STYLE}</style>
</head>
<body>
<header>
<h1>Slint Demos</h1>
<p>Demos of user interfaces built with <a href="https://slint.dev">Slint</a>. Each one runs in your browser.</p>
</header>
<main>
<ul class="demos">
{cards}
</ul>
</main>
{footer}
</body>
</html>
""",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
