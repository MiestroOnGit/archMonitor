# archMonitor documentation site

This directory holds the source for [archmonitor.miestro.dev](https://archmonitor.miestro.dev/).

Build the site:

```bash
cargo build --release
python3 scripts/generate-rule-examples.py
python3 scripts/verify-rule-examples.py
python3 scripts/verify-example-code.py
python3 scripts/build-docs-site.py
```

To include the version selector, run `python3 scripts/build-docs-versions.py` in a full checkout with release tags. It builds the current site at the root and each tagged site under its own path, such as `/v0.2.0/`. If a page is missing from a release, the selector marks that choice with “(home)” and opens the release’s introduction.

The current build script and `template.html` render every version. Change the template, styles or scripts once to update all releases. Each tag supplies its own `content/`, `nav.json`, `examples/` and JSON files under `assets/`. The build uses those files for that release's language menu, search index and recorded results. Releases before v0.5.0 have examples without recorded output.

In the template, `{{ROOT}}` leads to the selected version and `{{ASSETS}}` leads to the shared styles and scripts. For example, `/v0.2.0/rules/` loads `/v0.2.0/assets/search-index.js` and `/assets/site.js`.

The sitemap lists only the latest stable release. Pages on `main` and older releases use the matching page in that release as their canonical URL. If the release has no such page, they keep their own URLs.

`generate-rule-examples.py` writes the pass and fail trees under `docs-site/examples/` for Java, C#, TypeScript, JavaScript, Python, C, C++, Rust, Go, Kotlin, and Stub. The Go and Kotlin trees live in `go_kotlin_examples.py`, and the test matrix runs them as well. The trees of `no_unused_code` for the other languages live in `unused_code_examples.py`. It runs `archmonitor check` on each tree and stores the output and exit code, which the rule pages, the language pages, and the introduction show. `verify-rule-examples.py` runs the check again and compares. `verify-example-code.py` compiles those trees with each language toolchain, including `dotnet` for C#, `go` for Go, and `kotlinc` for Kotlin. On macOS, `brew install typescript kotlin` installs the two that are most often missing.

Preview it:

```bash
python3 -m http.server --directory docs-site/dist 8000
```

Open `http://127.0.0.1:8000/`.

Page bodies live in `docs-site/content/`. `{{RESULT <rule> <language> pass|fail}}` in a page body shows a recorded result. `{{FINDING <rule>}}` on a rule page shows the failing result for the language that the reader selected. The shared layout lives in `docs-site/template.html`. Sidebar order lives in `docs-site/nav.json`. The build writes the browser-ready site to `docs-site/dist/`.

In `nav.json`, `title` sets the sidebar label and heading. Set `page_title` when the label needs more context in a browser tab or search result. Use `description` for a short summary of the page.

## Styles

Edit [`docs-site/styles/`](styles/). Run `python3 scripts/build-docs-site.py` after each change. It joins the files in the order listed in `CSS_PARTS` and writes `docs-site/dist/assets/site.css`. Add a new stylesheet to that list once.

[`tokens.css`](styles/tokens.css) sets the layer order and holds the theme colors, fonts, spacing and shared sizes. To resize the header buttons and the copy button together, change `--control-size`. [`base.css`](styles/base.css) sets the page defaults and [`layout.css`](styles/layout.css) lays out the columns.

The `components` layer takes precedence over `prose`. Change article links in [`prose.css`](styles/prose.css) and the pager, heading links and contents in [`navigation.css`](styles/navigation.css). The other components live in `header.css`, `code.css`, `examples.css` and `cost.css`. Keep a component's variables, states and media queries with it.

[`assets/versions.css`](assets/versions.css) adjusts the header when the version selector is present. It sits outside the layers so those adjustments take precedence.

Pull requests run the browser checks on Linux. Run them from the repository root with Node 24 and a checkout that has the release tags.

```bash
python3 scripts/build-docs-versions.py
npm --prefix docs-site/tests ci
(cd docs-site/tests && npx playwright install --only-shell chromium)
npm --prefix docs-site/tests test
```

Rebuild the versioned site before rerunning the tests. For an intentional visual change, run `npm --prefix docs-site/tests test -- --update-snapshots` on Linux and review the changed images before committing them.

## Rule costs

`{{COST <rule>}}` on a rule page shows what the rule adds to the time and the memory of a check. On the overview of the rules, `{{COST check}}`, `{{COST rules}}` and `{{COST measured}}` show the cost of a check for each language, one line for each rule, and how the numbers were measured. They all read `docs-site/assets/check-cost.json`, and `assets/cost.js` draws the chart and the estimate of `no_duplicate_code` from the same file.

`scripts/measure-check-cost.py` writes that file. It runs `archmonitor check` on generated projects and on the source trees that `--sample` names, and then each rule alone on the large trees, nine times in turns with a check that has no rule. That takes several hours on a machine that does nothing else, so the build does not run it. Run it again when a change makes a rule faster or slower:

```bash
python3 scripts/measure-check-cost.py --work /tmp/check-cost \
  --sample java "Hibernate ORM 6.5.2" ~/code/hibernate-orm/hibernate-core/src/main/java \
  --sample python "Django 6.1.4" ~/code/django/django
```

For a new rule, `--add <rule>` measures that rule alone on the same source trees and adds it to the file. The numbers of the other rules stay, and the page of the new rule names the version that it was measured with. The script takes only every second file of a tree with more than a million lines. A rule that looks for uses in other files needs all of them: set `--max-lines` higher.

`--work` keeps the projects and the runs, so a run that stopped goes on where it was. Give each language at least one tree of 400,000 lines or more where you can: the rules are measured one by one on those. The script needs a release build, and names the commit of the build in the file when the build is `target/release/archmonitor` of an unchanged checkout.

## Publishing

[`Publish documentation`](../.github/workflows/pages.yml) builds the site on pull requests and deploys it from `main` when the site, the build script or the workflow changes. To publish again, open **Actions → Publish documentation → Run workflow** and pick `main`.

Under **Settings → Pages**, set **Source** to **GitHub Actions** and **Custom domain** to `archmonitor.miestro.dev`.
