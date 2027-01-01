const { defineConfig } = require("@playwright/test");

const port = Number(process.env.DOCS_PORT || 4173);
const baseURL = `http://127.0.0.1:${port}`;

module.exports = defineConfig({
	use: {
		baseURL,
		reducedMotion: "reduce",
		// Linux font settings can give identical text different subpixel colors.
		launchOptions: { args: ["--disable-lcd-text"] },
	},
	webServer: {
		command: `python3 -m http.server --bind 127.0.0.1 --directory ../dist ${port}`,
		url: baseURL,
		stderr: "ignore",
	},
});
