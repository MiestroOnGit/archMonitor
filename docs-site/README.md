# archMonitor documentation site

This directory holds the HTML documentation site. The source lives on `main` in `docs-site/`. The published site is the `gh-pages` branch.

Build the site:

```bash
cargo build --release
python3 scripts/generate-rule-examples.py
python3 scripts/verify-rule-examples.py
python3 scripts/verify-example-code.py
python3 scripts/build-docs-site.py
```

`generate-rule-examples.py` writes the pass and fail trees under `docs-site/examples/` for Java, C#, TypeScript, JavaScript, Python, C, C++, Rust, Go, Kotlin, and Stub. The Go and Kotlin trees live in `go_kotlin_examples.py`, and the test matrix runs them as well. It runs `archmonitor check` on each tree and stores the output and exit code, which the rule pages, the language pages, and the introduction show. `verify-rule-examples.py` runs the check again and compares. `verify-example-code.py` compiles those trees with each language toolchain, including `dotnet` for C#, `go` for Go, and `kotlinc` for Kotlin. On macOS, `brew install typescript kotlin` installs the two that are most often missing.

Preview it:

```bash
python3 -m http.server --directory docs-site/dist 8000
```

Open `http://127.0.0.1:8000/`.

Page bodies live in `docs-site/content/`. `{{RESULT <rule> <language> pass|fail}}` in a page body shows a recorded result. `{{FINDING <rule>}}` on a rule page shows the failing result for the language that the reader selected. The shared layout lives in `docs-site/template.html`. Sidebar order lives in `docs-site/nav.json`. The build writes the browser-ready site to `docs-site/dist/`.

Pull requests that change `docs-site/` run [`.github/workflows/pages.yml`](../.github/workflows/pages.yml) to build the site.

A push to `main` that changes `docs-site/` runs the same workflow, builds the site, and publishes `docs-site/dist/` to `gh-pages`. Merging to `main` is the publish event. GitHub Pages serves `gh-pages` at `https://miestroongit.github.io/archMonitor/`.

`workflow_dispatch` can also publish from `main`.
