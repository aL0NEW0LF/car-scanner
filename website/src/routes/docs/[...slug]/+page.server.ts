import { error } from '@sveltejs/kit';
import { docs } from '#lib/server/docs.js';
import { tableOfContents, toBlocks } from '#lib/server/markdown.js';
import type { EntryGenerator, PageServerLoad } from './$types';

export const entries: EntryGenerator = () => docs.map(({ slug }) => ({ slug }));

export const load: PageServerLoad = ({ params }) => {
	const at = docs.findIndex(({ slug }) => slug === params.slug.replace(/\/$/, ''));
	if (at < 0) error(404);

	const { title, description, group, href, markdown, source } = docs[at];
	const blocks = toBlocks(markdown, source);
	const neighbour = (index: number) =>
		docs[index]
			? { title: docs[index].title, group: docs[index].group, href: docs[index].href }
			: null;

	return {
		title,
		description,
		group,
		href,
		source,
		blocks,
		toc: tableOfContents(blocks),
		previous: neighbour(at - 1),
		next: neighbour(at + 1)
	};
};
