export type DocText = {
	title: string;
	group: string;
	href: string;
	markdown: string;
};

export type SearchResult = { title: string; group: string; href: string; excerpt: string };

let texts: Promise<DocText[]> | undefined;

/** The text of every docs page, fetched once. */
export function loadDocTexts(): Promise<DocText[]> {
	texts ??= fetch('/docs/search.json').then(async (response) => {
		if (!response.ok) throw new Error(`HTTP ${response.status}`);
		return (await response.json()) as DocText[];
	});
	// After a failure, the next search tries again.
	texts.catch(() => (texts = undefined));
	return texts;
}

/** Markdown without most of its marks, for excerpts. */
function plain(markdown: string): string {
	return markdown
		.replace(/^```.*$/gm, '')
		.replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
		.replace(/^\|[-| :]+\|$/gm, '')
		.replace(/\[([\w.]+)\]/g, '$1')
		.replace(/[*`#>|]/g, ' ')
		.replace(/\s+/g, ' ')
		.trim();
}

/** Pages with all the words of `query`, best first: words in a title count most, then in headings. */
export function searchDocs(texts: DocText[], query: string): SearchResult[] {
	const words = query.toLowerCase().split(/\s+/).filter(Boolean);
	if (words.length === 0) return [];

	return texts
		.map((page) => {
			const text = plain(page.markdown);
			const lower = text.toLowerCase();
			const title = `${page.title} ${page.group}`.toLowerCase();
			const headings = (page.markdown.match(/^#{2,4} .+$/gm) ?? []).join(' ').toLowerCase();
			let score = 0;
			for (const word of words) {
				if (title.includes(word)) score += 10;
				else if (headings.includes(word)) score += 5;
				else if (lower.includes(word)) score += 1;
				else return null;
			}
			const at = Math.max(0, lower.indexOf(words.find((word) => lower.includes(word)) ?? ''));
			const start = at < 40 ? 0 : text.lastIndexOf(' ', at - 30) + 1;
			const excerpt = (start > 0 ? '… ' : '') + text.slice(start, start + 140).trim() + ' …';
			return { score, title: page.title, group: page.group, href: page.href, excerpt };
		})
		.filter((result) => result !== null)
		.sort((a, b) => b.score - a.score)
		.slice(0, 8);
}
