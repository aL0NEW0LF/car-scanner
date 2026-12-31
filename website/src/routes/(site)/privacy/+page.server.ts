import { privacyPolicy } from '#lib/server/docs.js';
import { toBlocks } from '#lib/server/markdown.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = () => ({
	blocks: toBlocks(privacyPolicy.markdown, privacyPolicy.source)
});
