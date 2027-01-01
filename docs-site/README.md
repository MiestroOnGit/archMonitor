# archMonitor documentation site

Edit [content/](content/) for [archmonitor.miestro.dev](https://archmonitor.miestro.dev/) and the matching [Markdown guide](../docs/) in the same change. Run commands from the repository root.

## Preview

```bash
python3 scripts/build-docs-site.py
python3 -m http.server --directory docs-site/dist 8000
```

Open [localhost:8000](http://127.0.0.1:8000/). Rebuild after edits. The build writes to `docs-site/dist/`.

| To change | Edit |
| --- | --- |
| Page body | HTML fragment in [content/](content/) |
| Shared layout | [template.html](template.html) |
| Sidebar order, label, and heading | [nav.json](nav.json), using `title` for the label and heading |
| Browser title and search summary | `page_title` and `description` in `nav.json` |

## Versions

Run `python3 scripts/build-docs-versions.py` in a full checkout with release tags. It builds the current site at `/` and each stable tag with HTML docs under its own path, such as `/v0.2.0/`. If a release lacks a page, the selector marks it “(home)” and opens that release's introduction.

All versions share the current builder, template, styles, and scripts. Each tag supplies its own `content/`, `nav.json`, `examples/`, and JSON assets for its language menu, search index, and results. Tags before v0.5.0 have examples without recorded output.

- `{{ROOT}}` points to the selected version, as in `/v0.2.0/assets/search-index.js`.
- `{{ASSETS}}` points to shared files, as in `/assets/site.js`.

The sitemap lists only the latest stable release. Each page uses its counterpart in that release as the canonical URL, or its own URL if there is no match.

## Rule examples

For prose edits, use the recorded examples. After changing a rule or example, rebuild the CLI, regenerate the files, and check the diff.

```bash
cargo build --release
python3 scripts/generate-rule-examples.py
python3 scripts/verify-rule-examples.py
python3 scripts/verify-example-code.py
```

[generate-rule-examples.py](../scripts/generate-rule-examples.py) writes passing and failing projects for all 11 built-ins to [examples/](examples/). It records the output and exit code from `archmonitor check`. Go and Kotlin use [go_kotlin_examples.py](../scripts/go_kotlin_examples.py), also used by the test matrix. Other `no_unused_code` examples use [unused_code_examples.py](../scripts/unused_code_examples.py).

- `verify-rule-examples.py` reruns each check and compares output and exit code.
- `verify-example-code.py` checks the sources with each language's tools, including `dotnet`, `go`, and `kotlinc`. On macOS, `brew install typescript kotlin` installs TypeScript and Kotlin.

| Placeholder | Output |
| --- | --- |
| `{{RESULT <rule> <language> pass}}` or `fail` in place of `pass` | Recorded result for a specific example |
| `{{FINDING <rule>}}` | Failing result for the selected language on a rule page |

## Styles

The builder joins [styles/](styles/) into `dist/assets/site.css` in `CSS_PARTS` order. Add each new stylesheet to that list once.

- [tokens.css](styles/tokens.css) sets layer order, colors, fonts, spacing, and sizes. `--control-size` resizes the header and copy buttons together.
- [base.css](styles/base.css) sets page defaults. [layout.css](styles/layout.css) defines the columns.
- [prose.css](styles/prose.css) styles article links. [navigation.css](styles/navigation.css) covers the pager, heading links, and contents.
- The `components` layer overrides `prose`. Keep variables, states, and media queries with each component in `header.css`, `code.css`, `examples.css`, or `cost.css`.
- [versions.css](assets/versions.css) sits outside the layers so the version selector's header adjustments take precedence.

## Browser checks

Pull requests run these checks on Linux. Use Node 24 and a checkout with release tags.

```bash
python3 scripts/build-docs-versions.py
npm --prefix docs-site/tests ci
(cd docs-site/tests && npx playwright install --only-shell chromium)
npm --prefix docs-site/tests test
```

Rebuild the versioned site before rerunning tests. For intentional visual changes, run `npm --prefix docs-site/tests test -- --update-snapshots` on Linux and review the images before committing.

## Rule costs

The builder and [cost.js](assets/cost.js) read [check-cost.json](assets/check-cost.json). The script draws the chart and estimates the cost of `no_duplicate_code`.

| Placeholder | Output |
| --- | --- |
| `{{COST <rule>}}` | Time and memory added by one rule |
| `{{COST check}}` | Cost per language with the default rules |
| `{{COST rules}}` | Summary for each rule |
| `{{COST measured}}` | Benchmark method |

Rerun [measure-check-cost.py](../scripts/measure-check-cost.py) when performance changes. Use a release build and an idle machine. The benchmark takes hours and runs separately from the site build.

```bash
python3 scripts/measure-check-cost.py --work /tmp/check-cost \
  --sample java "Hibernate ORM 6.5.2" ~/code/hibernate-orm/hibernate-core/src/main/java \
  --sample python "Django 6.1.4" ~/code/django/django
```

The script checks generated projects and the trees named by `--sample`. For individual rules, supply at least one tree of 400,000 lines or more per language where possible. Each of nine rounds compares one rule at a time with checks that have no rules.

- `--work` keeps projects and results so interrupted runs can resume.
- `--add <rule>` measures a new rule on the same trees and preserves earlier results. The rule page identifies the version used.
- `--max-lines` defaults to one million lines per sample. Larger trees use a subset of files. Raise the limit for rules that need every file to find uses across the project.

For `target/release/archmonitor`, the script records a commit if the Rust sources, manifests, and lockfile are clean.

## Publishing

[Publish documentation](../.github/workflows/pages.yml) builds pull request changes to `docs-site/`, either build script, or the workflow. It deploys those changes from `main` and adds new tags after successful manual releases.

To republish, choose **Actions → Publish documentation → Run workflow** and select `main`. Under **Settings → Pages**, set **Source** to **GitHub Actions** and **Custom domain** to `archmonitor.miestro.dev`.
