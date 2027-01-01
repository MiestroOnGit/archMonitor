const { test, expect } = require("@playwright/test");

for (const theme of ["light", "dark"]) {
	test.describe(theme, () => {
		test.use({ colorScheme: theme, viewport: { width: 390, height: 400 } });

		test("mobile header, menu and copy button", async ({ page }) => {
			await page.goto("/");
			await page.evaluate(() => document.fonts.ready);
			await expect(page.locator(".site-header")).toHaveScreenshot(`header-${theme}.png`);

			const contents = page.getByRole("button", { name: "Contents" });
			await contents.click();
			await expect(page.locator(".site-nav")).toHaveScreenshot(`menu-${theme}.png`);
			await page.keyboard.press("Escape");
			await expect(contents).toBeFocused();
			await expect(page.locator(".nav-backdrop")).toBeHidden();

			const copy = page.locator(".copy-code").first();
			await copy.hover();
			await expect(copy).toHaveScreenshot(`copy-${theme}.png`);
		});

		test("article links can change independently of navigation", async ({ page }) => {
			await page.goto("/");
			await page.locator(".toc-disclosure summary").click();
			const link = page.locator(".sheet > p a").first();
			const navigation = page.locator(".heading-anchor, .toc-disclosure a, .pager a");
			const colors = () => navigation.evaluateAll(links => links.map(a => getComputedStyle(a).color));
			const original = await colors();
			await page.addStyleTag({ content: "@layer prose { .sheet a { color: rgb(1, 2, 3); } }" });
			await expect(link).toHaveCSS("color", "rgb(1, 2, 3)");
			expect(await colors()).toEqual(original);
		});

		test("header and copy buttons share the control size", async ({ page }) => {
			await page.goto("/");
			await page.addStyleTag({ content: ":root { --control-size: 52px; }" });
			for (const selector of [".contents-button", ".theme-toggle", ".github-link", ".copy-code"]) {
				const button = page.locator(selector).first();
				await expect(button).toHaveCSS("width", "52px");
				await expect(button).toHaveCSS("height", "52px");
			}
		});
	});
}

for (const path of ["/", "/rules/", "/v0.2.0/rules/", "/v0.9.0/rules/"]) {
	test(`stylesheet, fonts and version picker on ${path}`, async ({ page }) => {
		await page.goto(path);
		const sheet = page.locator('link[rel="stylesheet"][href$="assets/site.css"]');
		await expect(sheet).toHaveJSProperty("href", new URL("/assets/site.css", page.url()).href);
		const script = page.locator('script[src$="assets/site.js"]');
		await expect(script).toHaveJSProperty("src", new URL("/assets/site.js", page.url()).href);
		const fonts = await page.evaluate(async () => {
			const loaded = await Promise.all([...document.fonts].map(font => font.load()));
			return loaded.map(font => font.family);
		});
		expect(fonts).toEqual(expect.arrayContaining(["Bricolage Grotesque", "Literata", "Azeret Mono"]));
		await expect(page.locator(".docs-version")).toBeVisible();
		for (const width of [389, 390, 720]) {
			await page.setViewportSize({ width, height: 800 });
			await expect(page.locator(".site-header")).toHaveCSS("gap", width === 389 ? "8px" : "12px");
		}
		await expect(page.getByRole("searchbox")).toHaveCSS("width", "144px");
	});
}

test("copy and search use the selected release's content", async ({ page, context }) => {
	await context.grantPermissions(["clipboard-read", "clipboard-write"]);
	await page.goto("/v0.2.0/first-check.html");
	const block = page.locator(".code-block").first();
	const command = await block.locator("code").textContent();
	expect(command).toContain("cargo build --release");
	await block.locator(".copy-code").click();
	await expect(block.getByRole("status")).toHaveText("Copied");
	expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(command);

	await page.getByRole("searchbox").fill("max_package_width");
	const hit = page.locator(".search-results a").first();
	await expect(hit).toHaveJSProperty("href", new URL("/v0.2.0/rules/max-package-width.html", page.url()).href);
	await page.getByRole("searchbox").fill("Kotlin");
	await expect(page.locator(".search-results a")).toHaveCount(0);
});

test("older examples keep their languages and omit unrecorded output", async ({ page }) => {
	await page.route("https://cdn.jsdelivr.net/**", route => route.abort());
	await page.goto("/v0.9.0/");
	const language = page.locator("#example-language");
	await language.selectOption("go");
	const examples = page.waitForResponse("**/v0.2.0/examples/max_package_width.json");
	await page.goto("/v0.2.0/rules/max-package-width.html");
	await expect(language).toHaveValue("java");
	await expect(language.locator('option[value="go"], option[value="kotlin"]')).toHaveCount(0);
	await expect(page.locator(".dimension-line")).toHaveCSS("display", "flex");
	const data = await (await examples).json();
	expect(data.languages.python.pass).not.toHaveProperty("output");
	await language.selectOption("python");
	const passing = page.locator('[data-outcome="pass"]');
	await expect(passing.locator(".code-block code")).toHaveText(data.languages.python.pass.markdown);
	await expect(passing.locator(".copy-code")).toBeVisible();
	await expect(page.locator(".check-result")).toHaveCount(0);
});

test("navigation and contents switch at their breakpoints", async ({ page }) => {
	await page.goto("/");
	for (const width of [719, 720, 1099, 1100]) {
		await page.setViewportSize({ width, height: 800 });
		await expect(page.locator(".contents-button")).toBeVisible({ visible: width < 720 });
		await expect(page.locator(".site-nav")).toHaveCSS("position", width < 720 ? "fixed" : "sticky");
		await expect(page.locator(".toc-disclosure")).toBeVisible({ visible: width < 1100 });
		await expect(page.locator(".site-toc")).toBeVisible({ visible: width >= 1100 });
	}
});

test("search results open and close with the keyboard", async ({ page }) => {
	await page.goto("/");
	const search = page.getByRole("searchbox");
	await search.fill("config");
	await expect(page.locator(".search-results a").first()).toBeVisible();
	await search.press("Escape");
	await expect(page.locator(".search-results")).toBeHidden();
});

test("long source lines scroll but check output wraps", async ({ page }) => {
	await page.setViewportSize({ width: 390, height: 800 });
	await page.goto("/config.html");
	const line = page.locator(".code-block pre code").first();
	await expect(line).toHaveCSS("overflow-x", "auto");
	expect(await line.evaluate(code => code.scrollWidth > code.clientWidth)).toBe(true);

	await page.goto("/");
	const output = page.locator(".check-result-fail pre code").first();
	await expect(output).toHaveCSS("white-space", "pre-wrap");
	expect(await output.evaluate(code => code.scrollWidth <= code.clientWidth)).toBe(true);
});

test("copy clearance scales with the reader's font size", async ({ page }) => {
	await page.goto("/");
	for (const size of [14, 20]) {
		await page.addStyleTag({ content: `html { font-size: ${size}px; }` });
		await expect(page.locator(".code-block pre").first()).toHaveCSS("padding-right", `${3.25 * size}px`);
	}
});

test("warnings use the same padding and border as other code blocks", async ({ page }) => {
	await page.goto("/first-check.html");
	const code = page.locator("pre:not(.finding)").first();
	const warning = page.locator("pre.finding");
	for (const property of ["padding", "border-left"]) {
		const value = await code.evaluate((node, name) => getComputedStyle(node).getPropertyValue(name), property);
		await expect(warning).toHaveCSS(property, value);
	}
});

test("keyboard focus shows a measurement on the cost chart", async ({ page }) => {
	await page.route("https://cdn.jsdelivr.net/**", route => route.abort());
	await page.goto("/rules/no-duplicate-code.html");
	const chart = page.locator("#cost-chart-time");
	const svg = chart.locator("svg");
	await svg.focus();
	await expect(chart.locator(".cost-tip")).toBeVisible();
	await svg.press("Escape");
	await expect(chart.locator(".cost-tip")).toBeHidden();
});
