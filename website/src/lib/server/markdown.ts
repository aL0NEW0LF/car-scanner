import { Marked } from 'marked';
import path from 'node:path';
import { createHighlighter } from 'shiki';
import { REPO_URL } from '#lib/data/site.js';

export type TocEntry = { id: string; text: string; depth: number };

const THEME = 'github-dark-default';
const highlighter = await createHighlighter({
	themes: [THEME],
	langs: ['kotlin', 'rust', 'toml', 'shellscript']
});

/** The id GitHub gives a heading, so that links between headings work there and here. */
function slugify(text: string): string {
	return text
		.toLowerCase()
		.replace(/[^\p{L}\p{N}\s_-]/gu, '')
		.trim()
		.replace(/\s/g, '-');
}

const escapeHtml = (text: string) =>
	text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/** Turns our own Markdown into HTML. `source` is its file in the repository, which relative links start from. */
export function renderMarkdown(markdown: string, source: string) {
	const toc: TocEntry[] = [];
	const used = new Map<string, number>();

	const marked = new Marked({
		renderer: {
			heading({ tokens, depth }) {
				const text = this.parser.parseInline(tokens, this.parser.textRenderer);
				const slug = slugify(text);
				const count = used.get(slug) ?? 0;
				used.set(slug, count + 1);
				const id = count ? `${slug}-${count}` : slug;
				toc.push({ id, text, depth });
				return `<h${depth} id="${id}"><a href="#${id}">${this.parser.parseInline(tokens)}</a></h${depth}>\n`;
			},
			code({ text, lang }) {
				const known = lang && highlighter.getLoadedLanguages().includes(lang);
				return highlighter.codeToHtml(text, { lang: known ? lang : 'text', theme: THEME });
			},
			link({ href, tokens }) {
				const text = this.parser.parseInline(tokens);
				if (/^(#|\/(?!kotlin\/api|maven))/.test(href))
					return `<a href="${escapeHtml(href)}">${text}</a>`;
				const url = /^(\/|https?:)/.test(href)
					? href
					: `${REPO_URL}/blob/main/${path.posix.join(path.posix.dirname(source), href)}`;
				// rel="external": not a page of this app, so SvelteKit must leave it to the browser.
				return `<a href="${escapeHtml(url)}" rel="external">${text}</a>`;
			}
		}
	});

	const html = marked
		.parse(markdown, { async: false })
		// A wide table scrolls by itself instead of widening the page.
		.replaceAll(
			'<table>',
			'<div class="table" tabindex="0" role="region" aria-label="Table"><table>'
		)
		.replaceAll('</table>', '</table></div>');

	return { html, toc: toc.filter(({ depth }) => depth === 2 || depth === 3) };
}
