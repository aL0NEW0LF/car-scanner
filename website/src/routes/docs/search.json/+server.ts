import { json } from '@sveltejs/kit';
import { docs } from '#lib/server/docs.js';
import type { DocText } from '#lib/search.js';

export const prerender = true;

/** Every page's text, loaded when someone searches or copies a page. */
export function GET() {
	const texts: DocText[] = docs.map(({ slug, title, group, href, markdown }) => ({
		slug,
		title,
		group,
		href,
		markdown
	}));
	return json(texts);
}
