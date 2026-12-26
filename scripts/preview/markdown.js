// The subset of Discord Markdown used by the Worker. Steam text always enters
// the DOM as text nodes, including malformed Markdown and HTML-looking names.
export function renderEmoji({ name = "", id, animated }) {
	if (!/^\d{1,20}$/.test(id)) {
		return document.createTextNode(name);
	}
	const image = document.createElement("img");
	image.className = "emoji";
	image.alt = image.title = `:${name}:`;
	image.referrerPolicy = "no-referrer";
	image.addEventListener("error", () => image.replaceWith(image.alt), { once: true });
	image.src = `https://cdn.discordapp.com/emojis/${id}.${animated ? "gif" : "png"}?size=64`;
	return image;
}

const dateStyles = {
	t: { timeStyle: "short" },
	T: { timeStyle: "medium" },
	d: { dateStyle: "short" },
	D: { dateStyle: "long" },
	f: { dateStyle: "long", timeStyle: "short" },
	F: { dateStyle: "full", timeStyle: "short" },
};

function timestamp(seconds, style = "f") {
	const time = document.createElement("time");
	const date = new Date(Number(seconds) * 1000);
	time.dateTime = date.toISOString();
	time.title = date.toLocaleString(undefined, dateStyles.F);
	if (style === "R") {
		const delta = (date.getTime() - Date.now()) / 1000;
		const units = [
			["year", 31_557_600],
			["month", 2_629_800],
			["day", 86_400],
			["hour", 3600],
			["minute", 60],
			["second", 1],
		];
		const [unit, length] = units.find(([, size]) => Math.abs(delta) >= size) ?? units.at(-1);
		time.append(new Intl.RelativeTimeFormat().format(Math.round(delta / length), unit));
	} else {
		time.append(date.toLocaleString(undefined, dateStyles[style]));
	}
	return time;
}

// Match a linked label with escaped brackets and one level of [Mod] tags.
// The alternatives start with distinct characters to bound backtracking.
const maskedLink =
	/^\[((?:\\.|[^\\[\]]|\[(?:\\.|[^\\[\]])*\])+)\]\((https?:\/\/(?:[^\s()<>]|\([^\s()<>]*\))+)\)/i;
const formats = {
	"**": "strong",
	"*": "em",
	_: "em",
	__: "u",
	"~~": "s",
	"||": "button",
	"`": "code",
};

function inline(parent, text, linked = false, depth = 0) {
	if (depth >= 8) {
		parent.append(text);
		return;
	}
	let start = 0;
	for (let i = 0; i < text.length; i++) {
		const rest = text.slice(i);
		let node;
		let length;
		if (rest.startsWith("\\") && /^\\[\\*_`~|[\]<>#]/.test(rest)) {
			// Single pipes and hearts can show their backslash inside masked links.
			node =
				linked && /^\\(?:\|(?!\\\|)|<3)/.test(rest) && !text.slice(0, i).endsWith(String.raw`\|`)
					? rest.slice(0, 2)
					: rest[1];
			length = 2;
		} else if (text[i] === "<" && /^<a?:/.test(rest)) {
			const emoji = /^<(a?):(\w+):(\d{1,20})>/.exec(rest);
			if (!emoji) {
				continue;
			}
			node = renderEmoji({ animated: emoji[1], name: emoji[2], id: emoji[3] });
			length = emoji[0].length;
		} else if (rest.startsWith("<t:")) {
			const stamp = /^<t:(-?\d{1,12})(?::([tTdDfFR]))?>/.exec(rest);
			if (!stamp) {
				continue;
			}
			node = timestamp(stamp[1], stamp[2]);
			length = stamp[0].length;
		} else if (!linked && (text[i] === "[" || /^<?https?:\/\//i.test(rest))) {
			const link =
				maskedLink.exec(rest) ??
				/^<(https?:\/\/[^<>\s]+)>/i.exec(rest) ??
				/^(https?:\/\/[^<>\s]*[^<>\s.,!?:;])/i.exec(rest);
			if (!link) {
				continue;
			}
			const url = URL.parse(link[2] ?? link[1]);
			if (!url || !["https:", "http:"].includes(url.protocol)) {
				continue;
			}
			node = document.createElement("a");
			node.href = url.href;
			node.target = "_blank";
			node.rel = "noopener noreferrer";
			if (link[2]) {
				inline(node, link[1], true, depth + 1);
			} else {
				node.append(link[1]);
			}
			length = link[0].length;
		} else {
			const mark = /^(\*\*|__|~~|\|\||\*|_|`)/.exec(rest)?.[0];
			if (!mark || (mark === "_" && /\w/.test(text[i - 1] ?? ""))) {
				continue;
			}
			let end = mark.length;
			while (end < rest.length && !rest.startsWith(mark, end)) {
				end += rest[end] === "\\" ? 2 : 1;
			}
			if (end === mark.length || end >= rest.length) {
				continue;
			}
			node = document.createElement(formats[mark]);
			const content = rest.slice(mark.length, end);
			if (mark === "||") {
				node.type = "button";
				node.className = "spoiler";
				node.addEventListener("click", () => node.classList.toggle("revealed"));
			}
			if (mark === "`") {
				node.append(content);
			} else {
				inline(node, content, linked, depth + 1);
			}
			length = end + mark.length;
		}
		if (start < i) {
			parent.append(text.slice(start, i));
		}
		parent.append(node);
		start = i + length;
		i = start - 1;
	}
	if (start < text.length) {
		parent.append(text.slice(start));
	}
}

export function renderMarkdown(text) {
	const fragment = document.createDocumentFragment();
	let group;
	for (const line of text.split(/\r?\n/)) {
		const prefix = /^(#{1,4}|-#|>|[-*]|\d+\.)[ \t]+/.exec(line);
		const mark = prefix?.[1] ?? "";
		let tag = "div";
		let container;
		if (mark.startsWith("#")) {
			tag = "h" + mark.length;
		}
		if (mark === "-#") {
			tag = "small";
		}
		if (mark === ">") {
			container = "blockquote";
		}
		if (mark === "-" || mark === "*" || mark.endsWith(".")) {
			tag = "li";
			container = mark.endsWith(".") ? "ol" : "ul";
		}
		if (!container) {
			group = undefined;
		} else if (group?.localName !== container) {
			group = document.createElement(container);
			if (container === "ol") {
				group.start = Number.parseInt(mark, 10);
			}
			fragment.append(group);
		}
		const block = document.createElement(tag);
		const content = line.slice(prefix?.[0].length ?? 0);
		if (content) {
			inline(block, content);
		} else {
			block.append(document.createElement("br"));
		}
		(group ?? fragment).append(block);
	}
	return fragment;
}
