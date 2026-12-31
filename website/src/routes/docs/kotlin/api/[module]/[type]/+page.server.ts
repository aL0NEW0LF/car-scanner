import { error } from '@sveltejs/kit';
import { apiTypes } from '#lib/server/kotlin/reference.js';
import type { EntryGenerator, PageServerLoad } from './$types';

export const entries: EntryGenerator = () =>
	apiTypes.map(({ name, module }) => ({ module: module.name, type: name }));

export const load: PageServerLoad = ({ params }) =>
	apiTypes.find(({ name, module }) => name === params.type && module.name === params.module) ??
	error(404);
