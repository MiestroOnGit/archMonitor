(function () {
	var status = document.getElementById("cost-status");
	if (!status) {
		return;
	}
	var root = document.body.getAttribute("data-root") || "";
	var SVG = "http://www.w3.org/2000/svg";
	var MILLION = 1000000;
	var SERIES = [
		{ copied: false, fit: "plain", name: "Projects as they are", mark: "cost-mark-1" },
		{ copied: true, fit: "copied", name: "The same projects with every file twice", mark: "cost-mark-2" }
	];

	function element(name, className, text) {
		var node = document.createElement(name);
		if (className) {
			node.className = className;
		}
		if (text !== undefined) {
			node.textContent = text;
		}
		return node;
	}

	function shape(name, attributes) {
		var node = document.createElementNS(SVG, name);
		Object.keys(attributes || {}).forEach(function (key) {
			node.setAttribute(key, attributes[key]);
		});
		return node;
	}

	/* Two digits are all that an estimate is good for. */
	function rounded(value) {
		if (value <= 0) {
			return 0;
		}
		var unit = Math.pow(10, Math.floor(Math.log10(value)) - 1);
		return Math.round(value / unit) * unit;
	}

	function seconds(value) {
		if (value < 10) {
			return value.toFixed(1) + " s";
		}
		if (value < 120) {
			return Math.round(value) + " s";
		}
		if (value < 7200) {
			return rounded(value / 60) + " min";
		}
		return rounded(value / 3600) + " h";
	}

	function megabytes(value) {
		return value < 1000 ? Math.round(value) + " MB" : (value / 1000).toFixed(1) + " GB";
	}

	function count(value) {
		return Math.round(value).toLocaleString("en-US");
	}

	/* What the rule adds for a million lines, between code as it is and code where every file has a copy. */
	function ruleRates(data, options) {
		var fit = data.no_duplicate_code;
		var plain = options.names ? fit.names : fit.plain;
		var copied = options.names ? fit.names_copied : fit.copied;
		var rates = {};
		["serial", "parallel", "memory"].forEach(function (key) {
			rates[key] = plain[key] + (copied[key] - plain[key]) * options.share;
		});
		return rates;
	}

	/* The check of these lines of code without the rule, and what the rule adds. */
	function estimate(data, rows, options) {
		var check = { elapsed: 0, cpu: 0, memory: 0 };
		var adds = { elapsed: 0, cpu: 0, memory: 0 };
		var rule = ruleRates(data, options);
		var start = 0;
		rows.forEach(function (row) {
			var base = row.language.check;
			var size = row.lines / MILLION;
			check.elapsed += (base.serial + base.parallel / options.cores) * size;
			check.cpu += (base.serial + base.parallel) * size;
			check.memory += base.memory * size;
			start = Math.max(start, size > 0 ? base.memory_start : 0);
			adds.elapsed += (rule.serial + rule.parallel / options.cores) * size;
			adds.cpu += (rule.serial + rule.parallel) * size;
			adds.memory += rule.memory * size;
		});
		check.memory += Math.max(start, data.fixed_memory);
		return { check: check, adds: adds };
	}

	function niceStep(top, steps) {
		var raw = top / steps;
		var unit = Math.pow(10, Math.floor(Math.log10(raw)));
		var found = [1, 2, 2.5, 5, 10].filter(function (factor) {
			return factor * unit >= raw;
		})[0];
		return found * unit;
	}

	/* Dots for the measurements, and for each series the line of the estimate. */
	function drawChart(host, spec) {
		var width = Math.max(host.clientWidth, 260);
		var height = 260;
		var box = { left: 60, right: 16, top: 12, bottom: 34 };
		var plotWidth = width - box.left - box.right;
		var plotHeight = height - box.top - box.bottom;
		var points = [];
		spec.series.forEach(function (series) {
			series.points.forEach(function (point) {
				points.push({ series: series, point: point, value: Math.max(spec.of(point), 0) });
			});
		});
		points.sort(function (one, other) {
			return one.point.lines - other.point.lines;
		});
		var stepX = niceStep(points[points.length - 1].point.lines, 4);
		var topX = points[points.length - 1].point.lines * 1.04;
		var topValue = Math.max.apply(null, points.map(function (one) {
			return one.value;
		}).concat(spec.series.map(function (series) {
			return series.rate * topX / MILLION;
		})));
		var stepY = niceStep(topValue, 4);
		var topY = Math.ceil(topValue / stepY) * stepY;

		function x(lines) {
			return box.left + (lines / topX) * plotWidth;
		}

		function y(value) {
			return box.top + plotHeight - (value / topY) * plotHeight;
		}

		host.textContent = "";
		var svg = shape("svg", {
			viewBox: "0 0 " + width + " " + height,
			width: width,
			height: height,
			role: "img",
			tabindex: "0",
			"aria-label": spec.title + ", by lines of code. Use the arrow keys to read the measurements."
		});
		for (var value = 0; value <= topY + stepY / 2; value += stepY) {
			svg.appendChild(shape("line", {
				class: value === 0 ? "cost-axis" : "cost-grid",
				x1: box.left, x2: width - box.right, y1: y(value), y2: y(value)
			}));
			var label = shape("text", { class: "cost-tick", x: box.left - 8, y: y(value) + 4, "text-anchor": "end" });
			label.textContent = spec.tick(value);
			svg.appendChild(label);
		}
		for (var lines = 0; lines <= topX; lines += stepX) {
			var tick = shape("text", { class: "cost-tick", x: x(lines), y: height - 12, "text-anchor": "middle" });
			tick.textContent = count(lines);
			svg.appendChild(tick);
		}
		spec.series.forEach(function (series) {
			svg.appendChild(shape("line", {
				class: "cost-line " + series.mark,
				x1: x(0), y1: y(0), x2: x(topX), y2: y(series.rate * topX / MILLION)
			}));
		});
		points.forEach(function (one) {
			svg.appendChild(shape("circle", {
				class: "cost-dot " + one.series.mark, cx: x(one.point.lines), cy: y(one.value), r: 4
			}));
		});
		var ring = shape("circle", { class: "cost-ring", r: 7, visibility: "hidden" });
		svg.appendChild(ring);
		host.appendChild(svg);

		var tip = element("div", "cost-tip");
		tip.hidden = true;
		host.appendChild(tip);
		var shown = -1;

		function show(index) {
			shown = index;
			var one = points[index];
			var atX = x(one.point.lines);
			var atY = y(one.value);
			ring.setAttribute("cx", atX);
			ring.setAttribute("cy", atY);
			ring.setAttribute("visibility", "visible");
			tip.textContent = "";
			tip.appendChild(element("p", "cost-tip-title", one.point.title));
			var row = element("p", "cost-tip-row");
			row.appendChild(element("span", "cost-key-dot " + one.series.mark));
			row.appendChild(element("strong", "", spec.value(rounded(one.value))));
			row.appendChild(element("span", "cost-tip-name", "in " + count(one.point.lines) + " lines"));
			tip.appendChild(row);
			tip.appendChild(element("p", "cost-tip-name", one.series.name));
			tip.hidden = false;
			var left = atX + 14;
			if (left + tip.offsetWidth > width) {
				left = atX - 14 - tip.offsetWidth;
			}
			var top = atY - tip.offsetHeight - 10;
			tip.style.left = Math.max(left, 0) + "px";
			tip.style.top = (top < 0 ? atY + 14 : top) + "px";
		}

		function hide() {
			shown = -1;
			ring.setAttribute("visibility", "hidden");
			tip.hidden = true;
		}

		svg.addEventListener("pointermove", function (event) {
			var frame = svg.getBoundingClientRect();
			var atX = event.clientX - frame.left;
			var atY = event.clientY - frame.top;
			var nearest = 0;
			var least = Infinity;
			points.forEach(function (one, index) {
				var far = Math.pow(x(one.point.lines) - atX, 2) + Math.pow(y(one.value) - atY, 2);
				if (far < least) {
					least = far;
					nearest = index;
				}
			});
			show(nearest);
		});
		svg.addEventListener("pointerleave", hide);
		svg.addEventListener("focus", function () {
			show(shown < 0 ? points.length - 1 : shown);
		});
		svg.addEventListener("blur", hide);
		svg.addEventListener("keydown", function (event) {
			var move = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
			if (move) {
				event.preventDefault();
				show(Math.min(Math.max(shown + move, 0), points.length - 1));
			} else if (event.key === "Escape") {
				hide();
			}
		});
	}

	/* For each project and each part of it: what the rule added to its check. */
	function measurements(data) {
		var found = [];
		data.languages.forEach(function (language) {
			language.projects.forEach(function (project) {
				Object.keys(project.parts).forEach(function (name) {
					var part = project.parts[name];
					found.push({
						title: project.title + " (" + language.title + ")",
						copied: name === "copied",
						lines: part.lines,
						seconds: part.rule.elapsed - part.check.elapsed,
						memory: part.rule.memory - part.check.memory
					});
				});
			});
		});
		return found;
	}

	function figure(data) {
		var found = measurements(data);
		var fit = data.no_duplicate_code;

		function series(rate) {
			return SERIES.map(function (one) {
				return {
					name: one.name,
					mark: one.mark,
					rate: rate(fit[one.fit]),
					points: found.filter(function (point) {
						return point.copied === one.copied;
					})
				};
			});
		}

		var charts = [
			{
				host: document.getElementById("cost-chart-time"),
				title: "Time that the rule adds",
				series: series(function (rates) { return rates.serial + rates.parallel / data.threads; }),
				of: function (point) { return point.seconds; },
				tick: function (value) { return value === 0 ? "0" : value + " s"; },
				value: seconds
			},
			{
				host: document.getElementById("cost-chart-memory"),
				title: "Memory that the rule adds",
				series: series(function (rates) { return rates.memory; }),
				of: function (point) { return point.memory; },
				tick: function (value) { return value === 0 ? "0" : value + " MB"; },
				value: megabytes
			}
		];

		function draw() {
			charts.forEach(function (spec) {
				drawChart(spec.host, spec);
			});
		}

		var legend = document.getElementById("cost-legend");
		SERIES.forEach(function (one) {
			var item = element("li");
			item.appendChild(element("span", "cost-key-dot " + one.mark));
			item.appendChild(document.createTextNode(one.name));
			legend.appendChild(item);
		});
		var line = element("li");
		line.appendChild(element("span", "cost-key"));
		line.appendChild(document.createTextNode("The estimate for each"));
		legend.appendChild(line);

		var table = document.getElementById("cost-numbers");
		var head = element("tr");
		["Project", "Lines of code", "Time added", "Memory added"].forEach(function (title) {
			head.appendChild(element("th", "", title));
		});
		table.appendChild(head);
		found.forEach(function (point) {
			var row = element("tr");
			row.appendChild(element("td", "", point.title + (point.copied ? ", every file twice" : "")));
			row.appendChild(element("td", "cost-number", count(point.lines)));
			row.appendChild(element("td", "cost-number", seconds(rounded(Math.max(point.seconds, 0)))));
			row.appendChild(element("td", "cost-number", megabytes(rounded(Math.max(point.memory, 0)))));
			table.appendChild(row);
		});

		document.getElementById("cost-time-note").textContent = "Seconds on " + data.threads + " cores, by lines of code";
		draw();
		var pending = null;
		window.addEventListener("resize", function () {
			window.clearTimeout(pending);
			pending = window.setTimeout(draw, 150);
		});
	}

	function estimator(data) {
		var form = document.getElementById("cost-form");
		var rows = document.getElementById("cost-rows");
		var result = document.getElementById("cost-result");
		var copies = document.getElementById("cost-copies");
		var cores = document.getElementById("cost-cores");
		var names = document.getElementById("cost-names");
		var known = document.getElementById("cost-known");
		var headerLanguage = document.getElementById("example-language");

		function number(input, fallback) {
			var value = parseFloat(input.value);
			return isFinite(value) && value >= 0 ? value : fallback;
		}

		function update() {
			var picked = [];
			rows.querySelectorAll(".cost-row").forEach(function (row) {
				var language = data.languages.filter(function (one) {
					return one.id === row.querySelector("select").value;
				})[0];
				picked.push({ language: language, lines: number(row.querySelector("input"), 0) });
			});
			var options = {
				share: number(copies, 0),
				cores: Math.max(Math.round(number(cores, 1)), 1),
				names: names.checked
			};
			rows.classList.toggle("cost-rows-single", picked.length === 1);
			var cost = estimate(data, picked, options);
			var measured = number(known, 0);
			var speed = measured > 0 && cost.check.elapsed > 0 ? measured / cost.check.elapsed : 1;
			var lines = [
				["Time on " + options.cores + (options.cores === 1 ? " core" : " cores"), cost.check.elapsed * speed, cost.adds.elapsed * speed, seconds],
				["CPU time", cost.check.cpu * speed, cost.adds.cpu * speed, seconds],
				["Peak memory", cost.check.memory, cost.adds.memory, megabytes]
			];
			result.textContent = "";
			var table = element("table");
			var head = element("tr");
			["", "Without the rule", "The rule adds", "With the rule"].forEach(function (title) {
				head.appendChild(element("th", "", title));
			});
			table.appendChild(head);
			lines.forEach(function (line) {
				var row = element("tr");
				var without = rounded(line[1]);
				var adds = rounded(line[2]);
				row.appendChild(element("td", "", line[0]));
				row.appendChild(element("td", "cost-number", line[3](without)));
				row.appendChild(element("td", "cost-number cost-result-value", line[3](adds)));
				row.appendChild(element("td", "cost-number", line[3](rounded(without + adds))));
				table.appendChild(row);
			});
			result.appendChild(table);
		}

		function addRow(languageId, lines) {
			var row = element("div", "cost-row");
			var select = element("select");
			select.setAttribute("aria-label", "Language");
			data.languages.forEach(function (language) {
				var option = element("option", "", language.title);
				option.value = language.id;
				select.appendChild(option);
			});
			select.value = languageId;
			var input = element("input");
			input.type = "number";
			input.min = "0";
			input.step = "1000";
			input.value = String(lines);
			input.setAttribute("aria-label", "Lines of code");
			var remove = element("button", "cost-remove", "Remove");
			remove.type = "button";
			remove.addEventListener("click", function () {
				row.remove();
				update();
			});
			row.appendChild(select);
			row.appendChild(input);
			row.appendChild(element("span", "cost-unit", "lines"));
			row.appendChild(remove);
			rows.appendChild(row);
		}

		var ids = data.languages.map(function (language) {
			return language.id;
		});
		var first = headerLanguage && ids.indexOf(headerLanguage.value) >= 0 ? headerLanguage.value : ids[0];
		addRow(first, 200000);
		document.getElementById("cost-add").addEventListener("click", function () {
			var used = Array.prototype.map.call(rows.querySelectorAll("select"), function (select) {
				return select.value;
			});
			var free = ids.filter(function (id) {
				return used.indexOf(id) < 0;
			});
			addRow(free.length ? free[0] : ids[0], 100000);
			update();
		});
		cores.value = String(data.threads);
		form.addEventListener("input", update);
		form.addEventListener("submit", function (event) {
			event.preventDefault();
		});
		update();
	}

	fetch(root + "assets/check-cost.json")
		.then(function (response) {
			if (!response.ok) {
				throw new Error("HTTP " + response.status);
			}
			return response.json();
		})
		.then(function (data) {
			status.hidden = true;
			document.querySelectorAll("[data-cost]").forEach(function (node) {
				node.hidden = false;
			});
			figure(data);
			estimator(data);
		})
		.catch(function () {
			status.textContent = "The measurements could not be loaded, so the chart and the estimate are missing.";
		});
})();
