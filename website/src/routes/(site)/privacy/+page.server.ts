import { privacyPolicy } from '#lib/server/docs.js';
import { renderMarkdown } from '#lib/server/markdown.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = () => ({
	html: renderMarkdown(privacyPolicy.markdown, privacyPolicy.source).html
});
