import {
	API_HREF,
	type ApiLink,
	type ApiMember,
	type ApiModule,
	type ApiSection
} from '#lib/data/api.js';
import type { Block } from '#lib/data/blocks.js';
import { highlight, inlineMarkdown, toBlocks } from '../markdown.js';
import { compareWithDump } from './dump.js';
import { parseKotlin, type KDoc, type Member, type TypeDeclaration } from './parse.js';

/**
 * The API reference of the Kotlin library, read from its sources when the site is built. The build fails if it
 * differs from the API that the library itself records in libs/obd-kotlin/<module>/api.
 */

const LIBRARY = '../../../../../libs/obd-kotlin/';
const sources = import.meta.glob<string>(
	'../../../../../libs/obd-kotlin/*/src/{commonMain,jvmMain,main}/kotlin/**/*.kt',
	{ query: '?raw', import: 'default', eager: true }
);
const dumps = import.meta.glob<string>('../../../../../libs/obd-kotlin/*/api/*.api', {
	query: '?raw',
	import: 'default',
	eager: true
});
const descriptions = import.meta.glob<string>('../../../../../libs/obd-kotlin/*/Module.md', {
	query: '?raw',
	import: 'default',
	eager: true
});

type Type = TypeDeclaration & { module: Module; source: string; href: string };
type TopLevel = Member & { module: Module; source: string; id: string };
type Module = {
	name: string;
	href: string;
	types: Type[];
	functions: TopLevel[];
	description: string;
};

const modules: Module[] = ['core', 'android', 'simulator', 'signalsets'].map((folder) => {
	const name = `obd-${folder}`;
	const module: Module = {
		name,
		href: `${API_HREF}${name}/`,
		types: [],
		functions: [],
		description: descriptions[`${LIBRARY}${folder}/Module.md`]
	};
	const all: { types: TypeDeclaration[]; members: Member[] } = { types: [], members: [] };

	for (const [file, text] of Object.entries(sources)) {
		if (!file.startsWith(`${LIBRARY}${folder}/`)) continue;
		const source = file.replace('../../../../../', '');
		let found;
		try {
			found = parseKotlin(text);
		} catch (cause) {
			throw new Error(`Can't read ${source}: ${String(cause)}`, { cause });
		}
		all.types.push(...found.types);
		all.members.push(...found.members);

		const add = (type: TypeDeclaration) => {
			module.types.push({ ...type, module, source, href: `${module.href}${type.name}/` });
			type.nested.forEach(add);
		};
		found.types.forEach(add);
		module.functions.push(
			...withIds(found.members).map((member) => ({ ...member, module, source }))
		);
	}

	const differences = compareWithDump(all, dumps[`${LIBRARY}${folder}/api/${name}.api`]);
	if (differences.length > 0) {
		throw new Error(
			`The API reference of ${name} differs from the API that the library records:\n${differences.join('\n')}\n` +
				'If ./gradlew checkKotlinAbi passes, src/lib/server/kotlin/parse.ts misreads something.'
		);
	}
	module.types.sort((a, b) => a.name.localeCompare(b.name, 'en'));
	return module;
});

const allTypes = modules.flatMap(({ types }) => types);
const typesByName = new Map(allTypes.map((type) => [type.name, type]));
const topLevel = modules.flatMap(({ functions }) => functions);

/** Gives members the ids of their headings. Overloads after the first get a number. */
function withIds<T extends Member>(members: T[]): (T & { id: string })[] {
	const used = new Map<string, number>();
	return members.map((member) => {
		const name = member.kind === 'constructor' ? 'constructor' : member.name;
		const count = used.get(name) ?? 0;
		used.set(name, count + 1);
		return { ...member, id: count ? `${name}-${count}` : name };
	});
}

const hasMember = (type: Type, name: string) =>
	[...type.members, ...type.companion].some(
		(member) => member.kind !== 'constructor' && member.name === name
	);

/** Where a KDoc link such as `[ObdClient.connect]` leads, read inside `within`; null for a parameter, say. */
function findSymbol(label: string, within?: Type): string | null {
	// Module.md gives names with their package.
	const name = label.replace(/^io\.github\.[a-z\d.]+\.(?=\w+)/, '');

	for (let around = within?.name; around; around = around.split('.').slice(0, -1).join('.')) {
		const type = typesByName.get(around);
		if (type && hasMember(type, name)) return `${type.href}#${name}`;
		const nested = typesByName.get(`${around}.${name}`);
		if (nested) return nested.href;
	}
	const type = typesByName.get(name);
	if (type) return type.href;

	const [owner, member] = /^(.+)\.(\w+)$/.exec(name)?.slice(1) ?? ['', name];
	const ownerType = typesByName.get(owner) ?? typesByName.get(`${within?.name ?? ''}.${owner}`);
	if (ownerType && hasMember(ownerType, member)) return `${ownerType.href}#${member}`;
	const found = topLevel.find(
		(candidate) => candidate.name === member && (!owner || candidate.receiver === owner)
	);
	return found ? `${found.module.href}#${found.id}` : null;
}

/** KDoc's links in square brackets, as Markdown ones. What they name is code either way. */
function linkSymbols(text: string, within?: Type): string {
	return text
		.split(/(```[\s\S]*?```|`[^`]*`)/)
		.map((part, index) => {
			if (index % 2) return part;
			return part
				.replace(/\[([^\]]+)\]\[([\w.]+)\]/g, (_, label: string, target: string) => {
					const href = findSymbol(target, within);
					return href ? `[${label}](${href})` : label;
				})
				.replace(/\[([\w.]+)\](?![([])/g, (_, label: string) => {
					const href = findSymbol(label, within);
					const code = `\`${label.replace(/^io\.github\.[a-z\d.]+\./, '')}\``;
					return href ? `[${code}](${href})` : code;
				});
		})
		.join('');
}

const blocks = (text: string, source: string, within?: Type): Block[] =>
	toBlocks(linkSymbols(text, within), source, 'kotlin');
const inline = (text: string, source: string, within?: Type): string =>
	inlineMarkdown(linkSymbols(text.replace(/\s+/g, ' '), within), source);

/** What a comment says first. "e.g. …" doesn't end a sentence. */
function firstSentence(doc: KDoc): string {
	const paragraph = doc.text.split(/\n\s*\n/)[0].replace(/\s+/g, ' ');
	return /^.*?[.!?](?=\s+[A-Z[`]|$)/.exec(paragraph)?.[0] ?? paragraph;
}

/** A signature with its types linked to their pages. */
function signature(text: string, within?: Type) {
	const html = highlight(text, 'kotlin').replace(/>([^<]+)</g, (_, content: string) => {
		const linked = content.replace(/\b[A-Z]\w*(?:\.[A-Z]\w*)*\b/g, (name) => {
			const type = typesByName.get(name) ?? typesByName.get(`${within?.name ?? ''}.${name}`);
			return type && type !== within ? `<a href="${type.href}">${name}</a>` : name;
		});
		return `>${linked}<`;
	});
	return { text, html };
}

function describeMember(member: Member & { id: string }, source: string, within?: Type): ApiMember {
	const { doc } = member;
	return {
		id: member.id,
		name: member.name,
		labels: member.modifiers,
		signature: signature(member.signature, within),
		doc: blocks(doc.text, source, within),
		params: member.params
			.filter((param) => param.doc)
			.map((param) => ({ name: param.name, html: inline(param.doc, source, within) })),
		returns: inline(doc.returns, source, within),
		throws: doc.throws.map(({ type, text }) => ({
			type: inline(`[${type}]`, source, within),
			html: inline(text, source, within)
		}))
	};
}

function link(type: Type): ApiLink {
	return {
		name: type.name,
		kind: type.kind,
		href: type.href,
		summary: inline(firstSentence(type.doc), type.source, type)
	};
}

function describeType(type: Type) {
	const members = withIds([...type.members, ...type.companion]);
	const own = members.slice(0, type.members.length);
	const companion = members.slice(type.members.length);
	const extensions = topLevel.filter(({ receiver }) => receiver === type.name);
	const subtypes = allTypes.filter(({ supertypes, name }) =>
		supertypes.some((supertype) => {
			const plain = supertype.replace(/<.*/, '');
			return (
				plain === type.name || `${name.split('.').slice(0, -1).join('.')}.${plain}` === type.name
			);
		})
	);

	const section = (id: string, title: string, list: typeof members): ApiSection => ({
		id,
		title,
		members: list.map((member) => describeMember(member, type.source, type))
	});
	const kind = (wanted: Member['kind']) => own.filter((member) => member.kind === wanted);
	const constructors = kind('constructor');

	const sections: ApiSection[] = [
		section('constructors', constructors.length > 1 ? 'Constructors' : 'Constructor', constructors),
		section('values', 'Values', kind('entry')),
		section('properties', 'Properties', kind('property')),
		section('functions', 'Functions', kind('function')),
		section('companion', 'Companion object', companion),
		{
			id: 'extensions',
			title: 'Extension functions',
			links: extensions.map((member) => ({
				name: member.name,
				kind: member.module.name,
				href: `${member.module.href}#${member.id}`,
				summary: inline(firstSentence(member.doc), member.source)
			}))
		},
		{
			id: 'nested',
			title: 'Nested types',
			links: type.nested.map(({ name }) => link(typesByName.get(name)!))
		},
		{ id: 'subtypes', title: 'Subtypes', links: subtypes.map(link) }
	];

	return {
		name: type.name,
		kind: type.kind,
		module: { name: type.module.name, href: type.module.href },
		href: type.href,
		source: type.source,
		summary: firstSentence(type.doc).replace(/[[\]`*]/g, ''),
		signature: signature(type.signature, type),
		doc: blocks(type.doc.text, type.source, type),
		sections: sections.filter(({ members, links }) => (members ?? links ?? []).length > 0)
	};
}

function describeModule(module: Module) {
	// Module.md: a title, the description of the module, then that of its package.
	const text = module.description
		.replaceAll('\r\n', '\n')
		.split(/^# .*$/m)[1]
		.trim();
	const source = `libs/obd-kotlin/${module.name.replace('obd-', '')}/Module.md`;
	return {
		name: module.name,
		href: module.href,
		source,
		summary: inline(firstSentence({ text, params: {}, returns: '', throws: [] }), source),
		doc: blocks(text, source),
		types: module.types.map(link),
		functions: module.functions.map((member) => describeMember(member, member.source))
	};
}

export const apiModules = modules.map(describeModule);
export const apiTypes = allTypes.map(describeType);

/** For the navigation. */
export const apiNavigation: ApiModule[] = apiModules.map(({ name, href, types }) => ({
	name,
	href,
	types: types.map((type) => ({ ...type, summary: '' }))
}));

/** For the search: each type with the words of its comments and the names of its members. */
export const apiTexts = [
	...allTypes.map((type) => ({
		title: type.name,
		group: type.module.name,
		href: type.href,
		markdown: [
			type.doc.text,
			...[...type.members, ...type.companion]
				.filter((member) => member.kind !== 'constructor')
				.map((member) => `### ${member.name}\n${member.doc.text}`)
		].join('\n')
	})),
	...topLevel.map((member) => ({
		title: member.name,
		group: member.module.name,
		href: `${member.module.href}#${member.id}`,
		markdown: member.doc.text
	}))
];
