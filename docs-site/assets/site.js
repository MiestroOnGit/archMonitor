(function () {
	var themeToggle = document.getElementById("theme");
	var languageSelect = document.getElementById("example-language");
	var searchInput = document.getElementById("search");
	var searchResults = document.getElementById("search-results");
	var nav = document.getElementById("site-nav");
	var contentsButton = document.querySelector(".contents-button");
	var backdrop = document.querySelector(".nav-backdrop");
	var sheet = document.querySelector(".sheet");
	var codeBlockTemplate = document.getElementById("code-block");
	var media = window.matchMedia("(prefers-color-scheme: dark)");
	var lastFocus = null;

	function storedChoice() {
		try {
			return localStorage.getItem("archmonitor-theme");
		} catch (err) {
			return null;
		}
	}

	function resolvedTheme(choice) {
		if (choice === "light" || choice === "dark") {
			return choice;
		}
		return media.matches ? "dark" : "light";
	}

	function applyTheme(choice) {
		var resolved = resolvedTheme(choice);
		document.documentElement.setAttribute("data-theme", resolved);
		document.documentElement.setAttribute("data-theme-choice", choice);
		if (themeToggle) {
			themeToggle.setAttribute(
				"aria-label",
				resolved === "dark" ? "Switch to light theme" : "Switch to dark theme"
			);
			themeToggle.setAttribute("aria-pressed", resolved === "dark" ? "true" : "false");
		}
	}

	function setChoice(choice) {
		try {
			if (choice === "system") {
				localStorage.removeItem("archmonitor-theme");
			} else {
				localStorage.setItem("archmonitor-theme", choice);
			}
		} catch (err) {}
		applyTheme(choice);
		if (window.ARCHMONITOR_REFRESH_RENDER) {
			window.ARCHMONITOR_REFRESH_RENDER();
		}
	}

	applyTheme(storedChoice() === "light" || storedChoice() === "dark" ? storedChoice() : "system");

	if (themeToggle) {
		themeToggle.addEventListener("click", function () {
			var current = document.documentElement.getAttribute("data-theme");
			setChoice(current === "dark" ? "light" : "dark");
		});
	}

	function storedLanguage() {
		try {
			return localStorage.getItem("archmonitor-example-language");
		} catch (err) {
			return null;
		}
	}

	function saveLanguage(lang) {
		try {
			localStorage.setItem("archmonitor-example-language", lang);
		} catch (err) {}
	}

	if (languageSelect) {
		var storedLang = storedLanguage();
		if (storedLang) {
			languageSelect.value = storedLang;
		}
		languageSelect.addEventListener("change", function () {
			saveLanguage(languageSelect.value);
			if (window.ARCHMONITOR_REFRESH_RENDER) {
				window.ARCHMONITOR_REFRESH_RENDER();
			}
		});
	}

	document.querySelectorAll("a[data-language]").forEach(function (link) {
		link.addEventListener("click", function () {
			saveLanguage(link.getAttribute("data-language"));
		});
	});

	media.addEventListener("change", function () {
		var choice = storedChoice();
		if (choice !== "light" && choice !== "dark") {
			applyTheme("system");
			if (window.ARCHMONITOR_REFRESH_RENDER) {
				window.ARCHMONITOR_REFRESH_RENDER();
			}
		}
	});

	function closeSearch() {
		if (!searchResults) {
			return;
		}
		searchResults.hidden = true;
		searchResults.innerHTML = "";
	}

	function renderSearch(query) {
		if (!searchResults || !window.ARCHMONITOR_SEARCH) {
			return;
		}
		var needle = query.trim().toLowerCase();
		if (!needle) {
			closeSearch();
			return;
		}
		function inTitle(entry) {
			return entry.title.toLowerCase().indexOf(needle) !== -1 ? 1 : 0;
		}
		var hits = window.ARCHMONITOR_SEARCH.filter(function (entry) {
			return entry.text.indexOf(needle) !== -1;
		}).sort(function (a, b) {
			return inTitle(b) - inTitle(a);
		}).slice(0, 8);
		searchResults.innerHTML = "";
		if (!hits.length) {
			var empty = document.createElement("p");
			empty.textContent = "No pages match that search.";
			searchResults.appendChild(empty);
		} else {
			hits.forEach(function (entry) {
				var link = document.createElement("a");
				link.href = (document.body.getAttribute("data-root") || "") + entry.path;
				link.textContent = entry.title;
				searchResults.appendChild(link);
			});
		}
		searchResults.hidden = false;
	}

	if (searchInput) {
		searchInput.addEventListener("input", function () {
			renderSearch(searchInput.value);
		});
		searchInput.addEventListener("keydown", function (event) {
			if (event.key === "Escape") {
				closeSearch();
				searchInput.blur();
			}
		});
	}

	document.addEventListener("click", function (event) {
		if (!searchResults || searchResults.hidden) {
			return;
		}
		if (event.target === searchInput || searchResults.contains(event.target)) {
			return;
		}
		closeSearch();
	});

	function focusable(container) {
		return Array.prototype.slice.call(
			container.querySelectorAll("a, button, input, select, summary")
		).filter(function (node) {
			return !node.hasAttribute("disabled");
		});
	}

	function openNav() {
		if (!nav || !contentsButton) {
			return;
		}
		lastFocus = document.activeElement;
		nav.classList.add("is-open");
		contentsButton.setAttribute("aria-expanded", "true");
		if (backdrop) {
			backdrop.hidden = false;
		}
		document.body.classList.add("nav-open");
		var target = nav.querySelector('[aria-current="page"]') || focusable(nav)[0];
		if (target) {
			target.focus();
		}
	}

	function closeNav() {
		if (!nav || !contentsButton) {
			return;
		}
		nav.classList.remove("is-open");
		contentsButton.setAttribute("aria-expanded", "false");
		if (backdrop) {
			backdrop.hidden = true;
		}
		document.body.classList.remove("nav-open");
		if (lastFocus && lastFocus.focus) {
			lastFocus.focus();
		} else {
			contentsButton.focus();
		}
	}

	if (contentsButton) {
		contentsButton.addEventListener("click", function () {
			if (nav.classList.contains("is-open")) {
				closeNav();
			} else {
				openNav();
			}
		});
	}

	if (backdrop) {
		backdrop.addEventListener("click", closeNav);
	}

	if (nav) {
		nav.addEventListener("click", function (event) {
			if (event.target.closest("a") && window.matchMedia("(max-width: 719px)").matches) {
				closeNav();
			}
		});
	}

	document.addEventListener("keydown", function (event) {
		if (event.key === "Escape" && nav && nav.classList.contains("is-open")) {
			closeNav();
		}
		if (event.key !== "Tab" || !nav || !nav.classList.contains("is-open")) {
			return;
		}
		var items = focusable(nav);
		if (!items.length) {
			return;
		}
		var first = items[0];
		var last = items[items.length - 1];
		if (event.shiftKey && document.activeElement === first) {
			event.preventDefault();
			last.focus();
		} else if (!event.shiftKey && document.activeElement === last) {
			event.preventDefault();
			first.focus();
		}
	});

	document.querySelectorAll(".sheet h2, .sheet h3").forEach(function (heading) {
		if (!heading.id) {
			return;
		}
		var anchor = document.createElement("a");
		anchor.className = "heading-anchor";
		anchor.href = "#" + heading.id;
		anchor.setAttribute("aria-label", "Link to " + heading.textContent);
		anchor.textContent = "#";
		heading.appendChild(anchor);
	});

	function setActiveToc(id) {
		document.querySelectorAll(".site-toc a, .toc-disclosure a").forEach(function (link) {
			var active = link.getAttribute("href") === "#" + id;
			link.classList.toggle("is-active", active);
			if (active) {
				link.setAttribute("aria-current", "location");
			} else {
				link.removeAttribute("aria-current");
			}
		});
	}

	var headings = Array.prototype.slice.call(document.querySelectorAll(".sheet h2[id], .sheet h3[id]"));
	if (headings.length) {
		function currentHeading() {
			var current = headings[0];
			headings.forEach(function (heading) {
				if (heading.getBoundingClientRect().top <= 120) {
					current = heading;
				}
			});
			return current;
		}

		function syncToc() {
			var current = currentHeading();
			if (current) {
				setActiveToc(current.id);
			}
		}

		syncToc();
		window.addEventListener("scroll", syncToc, { passive: true });
		window.addEventListener("hashchange", syncToc);
		window.addEventListener("resize", syncToc);
	}

	function addCopyButtons(root) {
		root.querySelectorAll("pre:not(.mermaid) > code").forEach(function (code) {
			if (code.closest(".code-block") || !code.textContent.trim()) {
				return;
			}
			var pre = code.parentElement;
			var block = codeBlockTemplate.content.firstElementChild.cloneNode(true);
			var button = block.querySelector(".copy-code");
			var status = block.querySelector(".copy-status");
			var resetTimer;
			pre.replaceWith(block);
			block.prepend(pre);
			button.addEventListener("click", async function () {
				var source = pre.querySelector("code") || pre;
				try {
					await navigator.clipboard.writeText(source.textContent);
					status.textContent = "Copied";
				} catch (err) {
					window.getSelection().selectAllChildren(source);
					status.textContent = "Copy failed. Code selected.";
				}
				clearTimeout(resetTimer);
				resetTimer = setTimeout(function () { status.textContent = ""; }, 2000);
			});
		});
	}

	addCopyButtons(sheet);
	new MutationObserver(function (changes) {
		changes.forEach(function (change) {
			if (change.addedNodes.length && !change.target.closest(".code-block, .mermaid")) {
				addCopyButtons(change.target.closest("pre") || change.target);
			}
		});
	}).observe(sheet, { childList: true, subtree: true });

	var exampleMount = document.querySelector(".rule-examples");
	var diagramNodes = document.querySelectorAll(".rule-diagram .mermaid, pre.mermaid");
	if (!exampleMount && !diagramNodes.length) {
		return;
	}

	var CDN = {
		highlight: {
			src: "https://cdn.jsdelivr.net/npm/@highlightjs/cdn-assets@11.13.0/highlight.min.js",
			integrity: "sha384-UMsiOjbmGv1ol2vjUtOTDPN71jmOgxg9XMx1COgalJlvYvOoWBCdSHphcif+1FuY"
		},
		marked: {
			src: "https://cdn.jsdelivr.net/npm/marked@18.4.2/lib/marked.umd.js",
			integrity: "sha384-QvXNYvhpa+lukFijvdYPjJP+Qm5GmSdn1bMcP3nmWpGuIacZRn49EQA41RxKqYFT"
		},
		mermaid: {
			src: "https://cdn.jsdelivr.net/npm/mermaid@13.0.0/dist/mermaid.min.js",
			integrity: "sha384-TxQHtmX41zT7+Usuq2Lc2q3Scx8O5jnvSSzQp9Gc4i6ikEsihcZ8gi3eLehP3b5F"
		}
	};
	var LANGUAGES = [
		["java", "Java"],
		["csharp", "C#"],
		["typescript", "TypeScript"],
		["javascript", "JavaScript"],
		["python", "Python"],
		["c", "C"],
		["cpp", "C++"],
		["rust", "Rust"],
		["go", "Go"],
		["kotlin", "Kotlin"],
		["stub", "Stub"]
	];
	var exampleData = null;
	var librariesReady = null;

	function loadScript(entry) {
		return new Promise(function (resolve, reject) {
			var script = document.createElement("script");
			script.src = entry.src;
			script.integrity = entry.integrity;
			script.crossOrigin = "anonymous";
			script.onload = function () { resolve(); };
			script.onerror = function () { reject(new Error("Could not load " + entry.src)); };
			document.head.appendChild(script);
		});
	}

	function escapeHtml(text) {
		return String(text)
			.replace(/&/g, "&amp;")
			.replace(/</g, "&lt;")
			.replace(/>/g, "&gt;")
			.replace(/"/g, "&quot;");
	}

	function currentTheme() {
		return document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light";
	}

	function configureMarked() {
		if (!window.marked || window.marked.__archmonitorConfigured) {
			return;
		}
		window.marked.use({
			renderer: {
				code: function (token) {
					var text = token.text || "";
					var lang = (token.lang || "").trim().split(/\s+/)[0];
					if (lang === "mermaid") {
						return '<pre class="mermaid">' + escapeHtml(text) + "</pre>";
					}
					var language = lang || "plaintext";
					return '<pre><code class="language-' + escapeHtml(language) + '">' + escapeHtml(text) + "</code></pre>";
				}
			}
		});
		window.marked.__archmonitorConfigured = true;
	}

	function highlightCode(root) {
		if (!window.hljs) {
			return;
		}
		root.querySelectorAll("pre code").forEach(function (block) {
			window.hljs.highlightElement(block);
		});
	}

	function rememberDiagrams() {
		document.querySelectorAll(".mermaid").forEach(function (node) {
			if (!node.getAttribute("data-diagram")) {
				node.setAttribute("data-diagram", node.textContent);
			}
		});
	}

	function renderDiagrams() {
		if (!window.mermaid) {
			return Promise.resolve();
		}
		rememberDiagrams();
		document.querySelectorAll(".mermaid").forEach(function (node) {
			node.removeAttribute("data-processed");
			node.innerHTML = "";
			node.textContent = node.getAttribute("data-diagram") || "";
		});
		window.mermaid.initialize({
			startOnLoad: false,
			securityLevel: "strict",
			theme: currentTheme() === "dark" ? "dark" : "neutral",
			fontFamily: "Literata, Iowan Old Style, serif"
		});
		return window.mermaid.run({ querySelector: ".mermaid" });
	}

	function selectedLanguage() {
		if (languageSelect && languageSelect.value) {
			return languageSelect.value;
		}
		var stored = storedLanguage();
		if (stored && LANGUAGES.some(function (item) { return item[0] === stored; })) {
			return stored;
		}
		return "java";
	}

	function renderMarkdown(markdown) {
		if (!window.marked) {
			return "<pre><code>" + escapeHtml(markdown) + "</code></pre>";
		}
		return window.marked.parse(markdown);
	}

	function filePaths(files, fallbackText) {
		if (files) {
			return Object.keys(files);
		}
		return String(fallbackText || "")
			.split("\n")
			.map(function (line) { return line.trim(); })
			.filter(Boolean);
	}

	function buildFileTree(paths) {
		var root = { dirs: {}, files: [] };
		paths.slice().sort().forEach(function (path) {
			var parts = path.split("/").filter(Boolean);
			var node = root;
			for (var i = 0; i < parts.length - 1; i += 1) {
				if (!node.dirs[parts[i]]) {
					node.dirs[parts[i]] = { dirs: {}, files: [] };
				}
				node = node.dirs[parts[i]];
			}
			if (parts.length) {
				node.files.push(parts[parts.length - 1]);
			}
		});
		return root;
	}

	function appendTreeNodes(list, node) {
		Object.keys(node.dirs).sort().forEach(function (name) {
			var item = document.createElement("li");
			item.className = "file-tree-dir";
			var label = document.createElement("span");
			label.textContent = name;
			var nested = document.createElement("ul");
			item.appendChild(label);
			item.appendChild(nested);
			list.appendChild(item);
			appendTreeNodes(nested, node.dirs[name]);
		});
		node.files.slice().sort().forEach(function (name) {
			var item = document.createElement("li");
			item.className = "file-tree-file";
			item.textContent = name;
			list.appendChild(item);
		});
	}

	function fileTree(paths) {
		var tree = document.createElement("div");
		tree.className = "file-tree";
		var list = document.createElement("ul");
		tree.appendChild(list);
		appendTreeNodes(list, buildFileTree(paths));
		return tree;
	}

	// Same markup as result_panel in scripts/build-docs-site.py.
	function resultPanel(pair, outcome) {
		var applies = pair["expect_" + outcome];
		var state = !applies ? "skip" : outcome;
		var label = !applies ? "Does not apply" : outcome === "pass" ? "Passed" : "Failed";
		var figure = document.createElement("figure");
		figure.className = "check-result check-result-" + state;
		figure.innerHTML = "<figcaption><code>archmonitor check</code>" +
			'<span class="check-result-status">' + label + ", exit code " + pair[outcome].exit_code + "</span></figcaption>" +
			"<pre><code>" + escapeHtml(pair[outcome].output.trimEnd()) + "</code></pre>";
		return figure;
	}

	function showResult(body, pair, outcome) {
		var result = Array.prototype.find.call(body.querySelectorAll("p"), function (node) {
			return node.textContent.indexOf("Result:") === 0;
		});
		if (result) {
			result.after(resultPanel(pair, outcome));
		} else {
			body.prepend(resultPanel(pair, outcome));
		}
	}

	function enhanceExampleBody(body, files) {
		var layoutLabel = Array.prototype.find.call(body.querySelectorAll("p"), function (node) {
			return node.textContent.trim() === "Layout:";
		});
		if (layoutLabel && layoutLabel.nextElementSibling && layoutLabel.nextElementSibling.tagName === "PRE") {
			var block = layoutLabel.nextElementSibling;
			layoutLabel.nextElementSibling.replaceWith(fileTree(filePaths(files, block.textContent)));
		}
		Array.prototype.slice.call(body.querySelectorAll("p")).forEach(function (paragraph) {
			var code = paragraph.children.length === 1 && paragraph.children[0].tagName === "CODE"
				? paragraph.children[0]
				: null;
			var pre = paragraph.nextElementSibling;
			if (!code || !pre || pre.tagName !== "PRE") {
				return;
			}
			var figure = document.createElement("figure");
			figure.className = "code-file";
			var caption = document.createElement("figcaption");
			caption.textContent = code.textContent;
			paragraph.replaceWith(figure);
			figure.appendChild(caption);
			figure.appendChild(pre);
		});
	}

	function fillExamples() {
		if (!exampleMount || !exampleData) {
			return;
		}
		var lang = selectedLanguage();
		var pair = exampleData.languages[lang];
		var passBody = exampleMount.querySelector('[data-outcome="pass"]');
		var failBody = exampleMount.querySelector('[data-outcome="fail"]');
		if (!pair || !passBody || !failBody) {
			return;
		}
		passBody.innerHTML = renderMarkdown(pair.pass.markdown);
		failBody.innerHTML = renderMarkdown(pair.fail.markdown);
		enhanceExampleBody(passBody, pair.pass.files);
		enhanceExampleBody(failBody, pair.fail.files);
		highlightCode(exampleMount);
		showResult(passBody, pair, "pass");
		showResult(failBody, pair, "fail");
	}

	function fillFinding() {
		var mount = document.querySelector(".rule-finding");
		var lang = selectedLanguage();
		var pair = exampleData && exampleData.languages[lang];
		if (!mount || !pair) {
			return;
		}
		var name = LANGUAGES.filter(function (item) { return item[0] === lang; })[0][1];
		var intro = document.createElement("p");
		mount.innerHTML = "";
		mount.appendChild(intro);
		if (pair.expect_fail) {
			intro.textContent = "The failing " + name + " example on this page prints:";
			mount.appendChild(resultPanel(pair, "fail"));
		} else {
			intro.textContent = name + " has nothing for this check to report, so it never fails.";
		}
	}

	function showExampleError(message) {
		if (!exampleMount) {
			return;
		}
		exampleMount.querySelectorAll("[data-outcome]").forEach(function (node) {
			node.innerHTML = "";
			var note = document.createElement("p");
			note.className = "example-status";
			note.textContent = message;
			node.appendChild(note);
		});
	}

	function loadLibraries() {
		if (!librariesReady) {
			librariesReady = loadScript(CDN.highlight)
				.then(function () { return loadScript(CDN.marked); })
				.then(function () { return loadScript(CDN.mermaid); })
				.then(function () {
					configureMarked();
				});
		}
		return librariesReady;
	}

	function loadExamples() {
		if (!exampleMount) {
			return Promise.resolve();
		}
		var rule = exampleMount.getAttribute("data-rule");
		var root = document.body.getAttribute("data-root") || "";
		return fetch(root + "examples/" + rule + ".json")
			.then(function (response) {
				if (!response.ok) {
					throw new Error("Could not load examples for " + rule);
				}
				return response.json();
			})
			.then(function (payload) {
				exampleData = payload;
				fillFinding();
			});
	}

	window.ARCHMONITOR_REFRESH_RENDER = function () {
		fillFinding();
		fillExamples();
		renderDiagrams();
	};

	rememberDiagrams();
	Promise.all([loadExamples(), loadLibraries()])
		.then(function () {
			fillExamples();
			return renderDiagrams();
		})
		.catch(function (error) {
			showExampleError(error.message || "Examples could not be rendered.");
			renderDiagrams();
		});
})();
