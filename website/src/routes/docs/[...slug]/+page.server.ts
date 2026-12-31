import { error } from '@sveltejs/kit';
import { docs } from '#lib/server/docs.js';
import { renderMarkdown } from '#lib/server/markdown.js';
import type { EntryGenerator, PageServerLoad } from './$types';

export const entries: EntryGenerator = () => docs.map(({ slug }) => ({ slug }));

export const load: PageServerLoad = ({ params }) => {
	const at = docs.findIndex(({ slug }) => slug === params.slug.replace(/\/$/, ''));
	if (at < 0) error(404);

	const { slug, title, description, group, href, markdown, source } = docs[at];
	const neighbour = (index: number) =>
		docs[index]
			? { title: docs[index].title, group: docs[index].group, href: docs[index].href }
			: null;

	return {
		slug,
		title,
		description,
		group,
		href,
		source,
		...renderMarkdown(markdown, source),
		previous: neighbour(at - 1),
		next: neighbour(at + 1)
	};
};
