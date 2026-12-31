import { json } from '@sveltejs/kit';
import { docs } from '#lib/server/docs.js';
import { apiTexts } from '#lib/server/kotlin/reference.js';
import type { DocText } from '#lib/search.js';

export const prerender = true;

/** Every page's text, loaded when someone searches or copies a page. */
export function GET() {
	const texts: DocText[] = [
		...docs.map(({ title, group, href, markdown }) => ({ title, group, href, markdown })),
		...apiTexts
	];
	return json(texts);
}
