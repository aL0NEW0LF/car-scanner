type Section = { level: number; title: string; body: string };

/**
 * Splits a README at its headings down to level 3. Deeper ones stay in the text of their section. The first
 * section is what comes before any heading below the title.
 */
export function splitReadme(markdown: string): Section[] {
	const sections: Section[] = [{ level: 1, title: '', body: '' }];
	let fenced = false;
	for (const line of markdown.replaceAll('\r\n', '\n').split('\n')) {
		if (line.startsWith('```')) fenced = !fenced;
		const heading = fenced ? null : /^(#{1,3}) (.+)$/.exec(line);
		if (heading && heading[1].length === 1) continue;
		if (heading) sections.push({ level: heading[1].length, title: heading[2], body: '' });
		else sections[sections.length - 1].body += line + '\n';
	}
	return sections;
}

/** One page out of a README: the sections asked for, one heading level each. */
export function pickSections(markdown: string, titles: string[], intro = false): string {
	const all = splitReadme(markdown);
	const picked = titles.map((title) => {
		const section = all.find((candidate) => candidate.title === title);
		if (!section)
			throw new Error(`The README has no section "${title}" (see src/lib/data/docs.ts).`);
		return section;
	});
	// The page's own title already says what a single section is about, so its sub-headings move up.
	if (picked.length === 1 && !intro) return raise(picked[0].body, 2).trim();
	return [
		intro ? all[0].body.trim() : '',
		...picked.map(({ title, body }) => `## ${title}\n\n${raise(body, 1).trim()}`)
	]
		.filter(Boolean)
		.join('\n\n');
}

/** Moves the level 4 headings of a section up by `levels`. */
function raise(body: string, levels: number): string {
	return body.replace(/^#### /gm, '#'.repeat(4 - levels) + ' ');
}
