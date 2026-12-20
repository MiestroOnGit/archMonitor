# archMonitor documentation site

This directory holds the HTML documentation site. The source lives on the `docs` branch. The published site is the `gh-pages` branch.

Build the site:

```bash
python3 scripts/build-docs-site.py
```

Preview it:

```bash
python3 -m http.server --directory docs-site/dist 8000
```

Open `http://127.0.0.1:8000/`.

Page bodies live in `docs-site/content/`. The shared layout lives in `docs-site/template.html`. Sidebar order lives in `docs-site/nav.json`. The build writes the browser-ready site to `docs-site/dist/`.

A push to `docs` runs [`.github/workflows/pages.yml`](../.github/workflows/pages.yml). That workflow builds the site and publishes `docs-site/dist/` to `gh-pages`. GitHub Pages serves `gh-pages` at `https://miestroongit.github.io/archMonitor/`.
