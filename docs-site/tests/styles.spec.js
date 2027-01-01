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
	});
}

for (const path of ["/", "/v0.2.0/rules/", "/v0.9.0/rules/"]) {
	test(`version picker leaves room for search on ${path}`, async ({ page }) => {
		await page.goto(path);
		await expect(page.locator('link[rel="stylesheet"][href$="assets/site.css"]')).toHaveCount(1);
		const fonts = await page.evaluate(async () => {
			await document.fonts.ready;
			return [...document.fonts].filter(font => font.status === "loaded").map(font => font.family);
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
