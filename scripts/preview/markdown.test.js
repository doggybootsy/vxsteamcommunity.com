import { afterAll, expect, it } from "bun:test";
import { renderEmoji, renderMarkdown } from "./markdown.js";

// Capture DOM construction in Bun without loading a browser or requesting images.
function element(localName) {
	return {
		localName,
		nodes: [],
		append(...nodes) {
			this.nodes.push(...nodes);
		},
		get textContent() {
			return this.nodes.map((node) => node.textContent ?? node).join("");
		},
		addEventListener() {},
	};
}

const original = globalThis.document;
globalThis.document = {
	createDocumentFragment: () => element("fragment"),
	createElement: element,
	createTextNode: (textContent) => ({ textContent }),
};
afterAll(() => {
	globalThis.document = original;
});

it("formats a Steam artwork heading, byline, emoji and dates", () => {
	const [title, byline, stats] = renderMarkdown(
		"## [[Edit] Tea | Time <3](https://steamcommunity.com/id/test/)\n" +
			"by [Sugar](https://steamcommunity.com/id/sugar/) for **eden\\***\n" +
			"-# <:i_sky_calendar:123> Posted <t:1700000000:D> • Updated <t:1700000000:R>",
	).nodes;
	expect(title.localName).toBe("h2");
	expect(title.nodes[0]).toMatchObject({
		localName: "a",
		textContent: "[Edit] Tea | Time <3",
		href: "https://steamcommunity.com/id/test/",
		target: "_blank",
		rel: "noopener noreferrer",
	});
	expect(byline.nodes.at(-1)).toMatchObject({ localName: "strong", textContent: "eden*" });
	expect(stats.localName).toBe("small");
	expect(stats.nodes[0].src).toBe("https://cdn.discordapp.com/emojis/123.png?size=64");
	expect(stats.nodes[2].dateTime).toBe("2023-11-14T22:13:20.000Z");
	expect(stats.nodes[4].localName).toBe("time");
	expect(renderEmoji({ name: "🔗" }).textContent).toBe("🔗");
});

it("keeps escaped labels literal and handles parentheses in Market names", () => {
	const [line] = renderMarkdown(
		String.raw`**[\[Mod\] \*test\* \|\|hidden\|\|](https://example.com/(New))**`,
	).nodes;
	expect(line.nodes[0].nodes[0]).toMatchObject({
		localName: "a",
		href: "https://example.com/(New)",
		textContent: "[Mod] *test* ||hidden||",
	});
});

it("makes unnecessary punctuation escapes visible in masked links", () => {
	const [line] = renderMarkdown(String.raw`[Tea \| Time \<3](https://example.com/)`).nodes;
	expect(line.textContent).toBe(String.raw`Tea \| Time \<3`);
});

it("groups quotes and lists and preserves spoilers and nested formatting", () => {
	const [quote, list, line] = renderMarkdown(
		"> first\n> second\n- one\n- two\n||**bold**|| and *italic* __underline__ ~~strike~~",
	).nodes;
	expect(quote.localName).toBe("blockquote");
	expect(quote.nodes).toHaveLength(2);
	expect(list.nodes.map((node) => node.textContent)).toEqual(["one", "two"]);
	expect(line.nodes[0].className).toBe("spoiler");
	expect(line.nodes[0].nodes[0].localName).toBe("strong");
	expect(line.textContent).toBe("bold and italic underline strike");
});

it("never creates elements from HTML or links to executable protocols", () => {
	const literal =
		"<img src=x onerror=alert(1)> [x](javascript:alert(1)) [y](data:text/plain,hidden)";
	expect(renderMarkdown(literal).nodes[0].nodes).toEqual([literal]);
	expect(renderEmoji({ id: "../unsafe", name: "bad" }).textContent).toBe("bad");
});
