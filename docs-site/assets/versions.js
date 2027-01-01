(function () {
	var version = document.querySelector(".docs-version");
	version.addEventListener("change", function () {
		var choice = version.selectedOptions[0];
		var hash = choice.hasAttribute("data-home") ? "" : window.location.hash;
		window.location.assign(choice.value + hash);
	});
})();
