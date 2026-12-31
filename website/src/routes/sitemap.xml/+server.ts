import { API_HREF } from '#lib/data/api.js';
import { docPages } from '#lib/data/docs.js';
import { SITE_URL } from '#lib/data/site.js';
import { apiModules, apiTypes } from '#lib/server/kotlin/reference.js';

export const prerender = true;

export function GET() {
	const pages = [...docPages, ...apiModules, ...apiTypes].map(({ href }) => href);
	const paths = ['/', '/download/', '/privacy/', '/docs/', API_HREF, ...pages];
	const urls = paths.map((path) => `\t<url><loc>${SITE_URL}${path}</loc></url>`).join('\n');
	return new Response(
		`<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`,
		{ headers: { 'content-type': 'application/xml' } }
	);
}
