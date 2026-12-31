import { Marked, Parser, type Token, type Tokens } from 'marked';
import path from 'node:path';
import { createHighlighter } from 'shiki';
import { REPO_URL, SITE_URL } from '#lib/data/site.js';
import type { Block, TocEntry } from '#lib/data/blocks.js';

const THEME = 'github-dark-default';
const highlighter = await createHighlighter({
	themes: [THEME],
	langs: ['kotlin', 'rust', 'toml', 'shellscript']
});

export function highlight(code: string, lang = 'text'): string {
	const known = highlighter.getLoadedLanguages().includes(lang);
	return highlighter.codeToHtml(code, { lang: known ? lang : 'text', theme: THEME });
}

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

/** A renderer for our own Markdown. `source` is its file in the repository, which relative links start from. */
function createParser(source: string) {
	const marked = new Marked({
		renderer: {
			strong({ tokens }) {
				const text = this.parser.parseInline(tokens);
				return `<strong class="font-semibold text-foreground">${text}</strong>`;
			},
			codespan: ({ text }) => `<code class="inline-code">${escapeHtml(text)}</code>`,
			link({ href: address, tokens }) {
				const text = this.parser.parseInline(tokens);
				// The READMEs name this site's pages in full: here they are checked like any other page.
				const href = address.startsWith(`${SITE_URL}/`) ? address.slice(SITE_URL.length) : address;
				if (/^(#|\/(?!maven))/.test(href)) {
					return `<a class="text-link" href="${escapeHtml(href)}">${text}</a>`;
				}
				const url = /^(\/|https?:)/.test(href)
					? href
					: `${REPO_URL}/blob/main/${path.posix.join(path.posix.dirname(source), href)}`;
				// rel="external": not a page of this app, so SvelteKit must leave it to the browser.
				return `<a class="text-link" href="${escapeHtml(url)}" rel="external">${text}</a>`;
			}
		}
	});
	return { marked, parser: new Parser(marked.defaults) };
}

/** Turns Markdown into blocks for the Markdown component. `lang` is for code that doesn't say what it is. */
export function toBlocks(markdown: string, source: string, lang = 'text'): Block[] {
	const { marked, parser } = createParser(source);
	const used = new Map<string, number>();
	const inline = (tokens: Token[] | undefined) => parser.parseInline(tokens ?? []);

	const convert = (tokens: Token[]): Block[] =>
		tokens.flatMap((token): Block[] => {
			switch (token.type) {
				case 'heading': {
					const { tokens: content, depth } = token as Tokens.Heading;
					const text = parser.parseInline(content, parser.textRenderer);
					const slug = slugify(text);
					const count = used.get(slug) ?? 0;
					used.set(slug, count + 1);
					return [
						{
							type: 'heading',
							depth,
							id: count ? `${slug}-${count}` : slug,
							text,
							html: inline(content)
						}
					];
				}
				case 'code': {
					const code = token as Tokens.Code;
					return [{ type: 'code', text: code.text, html: highlight(code.text, code.lang || lang) }];
				}
				case 'list': {
					const { ordered, items } = token as Tokens.List;
					return [{ type: 'list', ordered, items: items.map((item) => convert(item.tokens)) }];
				}
				case 'table': {
					const { header, rows } = token as Tokens.Table;
					const cells = (row: Tokens.TableCell[]) => row.map((cell) => inline(cell.tokens));
					return [{ type: 'table', head: cells(header), rows: rows.map(cells) }];
				}
				case 'blockquote':
					return [{ type: 'note', blocks: convert((token as Tokens.Blockquote).tokens) }];
				case 'paragraph':
				case 'text':
					return [{ type: 'paragraph', html: inline((token as Tokens.Paragraph).tokens) }];
				case 'space':
					return [];
				default:
					throw new Error(`Markdown that the site can't show yet: ${token.type} in ${source}`);
			}
		});

	return convert(marked.lexer(markdown));
}

/** One line of Markdown as HTML, without a paragraph around it. */
export function inlineMarkdown(markdown: string, source: string): string {
	const { marked, parser } = createParser(source);
	return parser.parseInline(marked.Lexer.lexInline(markdown, marked.defaults));
}

export function tableOfContents(blocks: Block[]): TocEntry[] {
	return blocks
		.filter((block) => block.type === 'heading')
		.filter(({ depth }) => depth === 2 || depth === 3)
		.map(({ id, text, depth }) => ({ id, text, depth }));
}
