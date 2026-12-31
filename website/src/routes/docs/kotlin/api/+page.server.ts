import { apiModules } from '#lib/server/kotlin/reference.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = () => ({
	modules: apiModules.map(({ name, href, summary, types }) => ({
		name,
		href,
		summary,
		kind: `${types.length} types`
	}))
});
