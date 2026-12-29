(function () {
	var version = document.querySelector(".docs-version");
	version.addEventListener("change", function () {
		var choice = version.selectedOptions[0];
		var hash = choice.hasAttribute("data-home") ? "" : window.location.hash;
		window.location.assign(choice.value + hash);
	});

	// Older releases may lack the reader's preferred example language.
	var language = document.getElementById("example-language");
	if (language && language.selectedIndex === -1) {
		language.selectedIndex = 0;
	}
})();
