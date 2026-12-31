/** Markdown, ready for the Markdown component. The HTML in it is ours: it is made when the site is built. */
export type Block =
	| { type: 'heading'; depth: number; id: string; text: string; html: string }
	| { type: 'paragraph'; html: string }
	| { type: 'list'; ordered: boolean; items: Block[][] }
	| { type: 'table'; head: string[]; rows: string[][] }
	| { type: 'code'; text: string; html: string }
	| { type: 'note'; blocks: Block[] };

export type TocEntry = { id: string; text: string; depth: number };
