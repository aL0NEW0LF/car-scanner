import type { Block } from './blocks.js';

export const API_HREF = '/docs/kotlin/api/';

/** A type or a function, in a list. */
export type ApiLink = { name: string; kind: string; href: string; summary: string };

export type ApiModule = {
	name: string;
	href: string;
	types: ApiLink[];
};

export type ApiMember = {
	id: string;
	name: string;
	labels: string[];
	signature: { text: string; html: string };
	doc: Block[];
	params: { name: string; html: string }[];
	returns: string;
	throws: { type: string; html: string }[];
};

export type ApiSection = { id: string; title: string; members?: ApiMember[]; links?: ApiLink[] };
