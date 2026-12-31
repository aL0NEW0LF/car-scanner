import { error } from '@sveltejs/kit';
import { apiModules } from '#lib/server/kotlin/reference.js';
import type { EntryGenerator, PageServerLoad } from './$types';

export const entries: EntryGenerator = () => apiModules.map(({ name }) => ({ module: name }));

export const load: PageServerLoad = ({ params }) =>
	apiModules.find(({ name }) => name === params.module) ?? error(404);
