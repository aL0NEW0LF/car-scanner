import { apiNavigation } from '#lib/server/kotlin/reference.js';
import type { LayoutServerLoad } from './$types';

export const load: LayoutServerLoad = () => ({ apiNavigation });
