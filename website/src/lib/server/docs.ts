import kotlinReadme from '../../../../libs/obd-kotlin/README.md?raw';
import rustReadme from '../../../../libs/obdii-rust/README.md?raw';
import { docPages } from '#lib/data/docs.js';
import { pickSections, splitReadme } from './readme.js';

const READMES = {
	kotlin: { markdown: kotlinReadme, source: 'libs/obd-kotlin/README.md' },
	rust: { markdown: rustReadme, source: 'libs/obdii-rust/README.md' }
};

/** Sections of the Kotlin README for people who work on the library, not with it. */
const LEFT_OUT = ['Building', 'Public API check', 'License'];

const guides = import.meta.glob<string>('../../docs/*.md', {
	query: '?raw',
	import: 'default',
	eager: true
});

export const docs = docPages.map((page) => {
	if (!page.readme) {
		const markdown = guides[`../../docs/${page.slug}.md`];
		if (!markdown) throw new Error(`src/docs/${page.slug}.md is missing.`);
		return { ...page, markdown, source: `website/src/docs/${page.slug}.md` };
	}
	const { file, sections, intro } = page.readme;
	const { markdown, source } = READMES[file];
	return {
		...page,
		markdown: sections
			? pickSections(markdown, sections, intro)
			: markdown
					.replaceAll('\r\n', '\n')
					.replace(/^# .+\n/, '')
					.trim(),
		source
	};
});

export const privacyPolicy = {
	markdown: guides['../../docs/privacy.md'],
	source: 'website/src/docs/privacy.md'
};

// A new section of the README must not go missing here without anyone noticing.
const shown = new Set(docPages.flatMap((page) => page.readme?.sections ?? []));
const forgotten = splitReadme(kotlinReadme)
	.map(({ title }) => title)
	.filter((title) => title && !shown.has(title) && !LEFT_OUT.includes(title));
if (forgotten.length > 0) {
	throw new Error(
		`Sections of libs/obd-kotlin/README.md that no page shows: ${forgotten.join(', ')}. ` +
			'Add them to a page in src/lib/data/docs.ts, or to LEFT_OUT in src/lib/server/docs.ts.'
	);
}
