/**
 * Reads the public declarations and their KDoc out of Kotlin source text.
 *
 * It isn't a Kotlin compiler. It relies on the library's rules: `explicitApi()`, so everything public says so, and
 * the official code style, so a declaration starts a line. `dump.ts` compares what it finds with the public API that
 * the compiler recorded, so a declaration that it misreads or misses fails the build.
 */

export type KDoc = {
	text: string;
	/** From `@param` and `@property`. */
	params: Record<string, string>;
	returns: string;
	throws: { type: string; text: string }[];
};

export type Param = { name: string; text: string; doc: string };

export type Member = {
	kind: 'constructor' | 'property' | 'function' | 'entry';
	name: string;
	/** What an extension extends. */
	receiver: string;
	/** `suspend`, `const`, `operator`… */
	modifiers: string[];
	signature: string;
	params: Param[];
	doc: KDoc;
};

export type TypeDeclaration = {
	/** "class", "data class", "sealed interface"… */
	kind: string;
	/** With the types around it: "SimulatedEcu.Reply". */
	name: string;
	signature: string;
	supertypes: string[];
	doc: KDoc;
	members: Member[];
	/** Members of the companion object, called on the type itself. */
	companion: Member[];
	nested: TypeDeclaration[];
};

export type Declarations = { types: TypeDeclaration[]; members: Member[] };

const MODIFIERS =
	'public|private|internal|protected|override|suspend|data|enum|sealed|open|abstract|final|const|lateinit|inline|value|operator|infix|tailrec|companion|inner|annotation';
const DECLARATION = new RegExp(
	`((?:(?:${MODIFIERS})\\s+)*)(class|interface|object|fun|val|var|typealias|constructor)\\b`,
	'y'
);
const HIDDEN_SETTER = /(?:private|internal|protected)\s+set\b/y;
const NOT_PUBLIC = /\b(?:private|internal|protected)\b/;
/** Every type has these; the library's own versions add nothing to read about. */
const FROM_ANY = new Set(['toString', 'equals', 'hashCode']);

const NO_DOC: KDoc = { text: '', params: {}, returns: '', throws: [] };
const CLOSING: Record<string, string> = { '(': ')', '[': ']', '{': '}' };

/** The position after the string, comment, bracketed part or single character at `i`. */
function skip(source: string, i: number): number {
	const rest = (text: string) => source.startsWith(text, i);
	if (rest('//')) {
		const end = source.indexOf('\n', i);
		return end < 0 ? source.length : end;
	}
	if (rest('/*')) return source.indexOf('*/', i) + 2;
	if (rest('"""')) {
		let end = source.indexOf('"""', i + 3) + 3;
		while (source[end] === '"') end++;
		return end;
	}
	if (source[i] === '"') {
		let at = i + 1;
		while (source[at] !== '"') {
			if (source[at] === '\\') at += 2;
			else if (source.startsWith('${', at)) at = skip(source, at + 1);
			else at++;
		}
		return at + 1;
	}
	if (source[i] === "'") return source.indexOf("'", source[i + 1] === '\\' ? i + 3 : i + 2) + 1;
	const closing = CLOSING[source[i]];
	if (closing) {
		let at = i + 1;
		while (source[at] !== closing) {
			if (at >= source.length) throw new Error(`Unclosed ${source[i]}: ${source.slice(i, i + 80)}`);
			at = skip(source, at);
		}
		return at + 1;
	}
	return i + 1;
}

const skipSpace = (source: string, i: number) => {
	while (/\s/.test(source[i] ?? '')) i++;
	return i;
};

/** The position after the `>` that closes the `<` at `i`. */
function skipTypeArguments(source: string, i: number): number {
	let depth = 0;
	do {
		if (source.startsWith('->', i)) i += 2;
		else if (source[i] === '<' || source[i] === '>') depth += source[i++] === '<' ? 1 : -1;
		else i = skip(source, i);
	} while (depth > 0);
	return i;
}

/** The end of the type at `i`: before its default value, its body, its accessors or the end of the line. */
function skipType(source: string, i: number): number {
	while (i < source.length && !/[={\n,]/.test(source[i])) {
		if (/^\s+(?:get\(\)|by\b)/.test(source.slice(i, i + 12))) break;
		if (source.startsWith('->', i)) i += 2;
		else i = source[i] === '<' ? skipTypeArguments(source, i) : skip(source, i);
	}
	return i;
}

function readName(source: string, i: number): [name: string, end: number] {
	const match = /[\w`]*/y;
	match.lastIndex = i;
	const name = match.exec(source)?.[0] ?? '';
	return [name, i + name.length];
}

export function parseKDoc(comment: string): KDoc {
	const lines = comment
		.replace(/^\/\*\*/, '')
		.replace(/\*\/$/, '')
		.split('\n')
		.map((line) => line.replace(/^\s*\* ?/, '').trimEnd());
	const doc: KDoc = { text: '', params: {}, returns: '', throws: [] };
	const parts = lines.join('\n').split(/^\s*(?=@(?:param|property|return|throws|see)\b)/m);
	for (const part of parts) {
		const tag = /^@(\w+)\s*([\s\S]*)$/.exec(part);
		if (!tag) {
			doc.text = part.trim();
			continue;
		}
		const [, kind, content] = tag;
		if (kind === 'return') doc.returns = content.trim();
		else {
			const [, name, text] = /^(\S+)\s*([\s\S]*)$/.exec(content) ?? ['', content, ''];
			if (kind === 'throws') doc.throws.push({ type: name, text: text.trim() });
			else doc.params[name] = text.trim();
		}
	}
	return doc;
}

type RawParam = Param & {
	property: 'val' | 'var' | null;
	visible: boolean;
	type: string;
	kdoc: KDoc;
};

/** The parameters between the parentheses `source` is made of. */
function parseParams(source: string): RawParam[] {
	const params: RawParam[] = [];
	let i = 1;
	const end = source.length - 1;
	while ((i = skipSpace(source, i)) < end) {
		let kdoc = NO_DOC;
		while (source[i] === '/' || source[i] === '@') {
			const start = i;
			if (source[i] === '/') {
				i = skip(source, i);
				if (source.startsWith('/**', start)) kdoc = parseKDoc(source.slice(start, i));
			} else {
				i = readName(source, i + 1)[1];
				if (source[i] === '(') i = skip(source, i);
			}
			i = skipSpace(source, i);
		}
		if (i >= end) break;
		const start = i;
		while (i < end && source[i] !== ',') {
			if (source.startsWith('->', i)) i += 2;
			else
				i =
					/[<]/.test(source[i]) && /\w/.test(source[i - 1])
						? skipTypeArguments(source, i)
						: skip(source, i);
		}
		const raw = source.slice(start, i).replace(/\s+/g, ' ').trim();
		i++;
		const match = new RegExp(
			`^((?:(?:${MODIFIERS}|vararg|noinline|crossinline)\\s+)*)(?:(val|var)\\s+)?(\\w+): (.*)$`
		).exec(raw);
		if (!match) throw new Error(`Not a parameter: ${raw}`);
		const [, modifiers, property, name, rest] = match;
		const vararg = /\bvararg\b/.test(modifiers) ? 'vararg ' : '';
		params.push({
			name,
			text: `${vararg}${name}: ${rest}`,
			doc: kdoc.text,
			kdoc,
			property: (property as 'val' | 'var' | undefined) ?? null,
			visible: !NOT_PUBLIC.test(modifiers),
			type: rest.slice(0, skipType(rest, 0)).trim()
		});
	}
	return params;
}

/** On one line if it fits, or else with a line for each parameter, as in Kotlin's code style. */
function callable(start: string, params: Param[], end = ''): string {
	const oneLine = `${start}(${params.map(({ text }) => text).join(', ')})${end}`;
	if (oneLine.length <= 76 || params.length === 0) return oneLine;
	return `${start}(\n${params.map(({ text }) => `    ${text},\n`).join('')})${end}`;
}

const publicParams = (params: RawParam[], doc: KDoc): Param[] =>
	params.map(({ name, text, doc: own }) => ({ name, text, doc: own || doc.params[name] || '' }));

export function parseKotlin(file: string): Declarations {
	const source = file.replaceAll('\r\n', '\n');
	const start = /^(?:package .*|import .*|@file:.*|\s*)$/m;
	// The package and the imports hold no declarations, but their lines could look like one.
	const lines = source.split('\n');
	let first = 0;
	while (first < lines.length && start.test(lines[first])) first++;
	return parseBody(lines.slice(first).join('\n'), '');
}

function parseBody(source: string, outer: string): Declarations {
	const found: Declarations = { types: [], members: [] };
	let i = 0;
	let doc = NO_DOC;
	let hidden = false;
	let lineStart = true;

	while (i < source.length) {
		if (/\s/.test(source[i])) {
			if (source[i] === '\n') lineStart = true;
			i++;
			continue;
		}
		if (source[i] === '/' && /[/*]/.test(source[i + 1])) {
			const end = skip(source, i);
			if (source.startsWith('/**', i)) doc = parseKDoc(source.slice(i, end));
			i = end;
			continue;
		}
		if (lineStart && source[i] === '@') {
			const begin = i;
			i = readName(source, i + 1)[1];
			if (source[i] === '(') i = skip(source, i);
			// Only there for programs that were compiled against an older version.
			if (/^@Deprecated\([\s\S]*HIDDEN/.test(source.slice(begin, i))) hidden = true;
			continue;
		}
		if (lineStart) {
			HIDDEN_SETTER.lastIndex = i;
			const last = found.members.at(-1);
			if (HIDDEN_SETTER.test(source) && last)
				last.signature = last.signature.replace(/^var /, 'val ');
			DECLARATION.lastIndex = i;
			const match = DECLARATION.exec(source);
			if (match) {
				const modifiers = match[1].split(/\s+/).filter(Boolean);
				const visible =
					!hidden && !NOT_PUBLIC.test(match[1]) && /\b(?:public|override)\b/.test(match[1]);
				i = parseDeclaration(
					source,
					i + match[0].length,
					match[2],
					modifiers,
					visible,
					doc,
					outer,
					found
				);
				doc = NO_DOC;
				hidden = false;
				lineStart = false;
				continue;
			}
		}
		lineStart = false;
		i = skip(source, i);
	}
	return found;
}

/** Adds the declaration whose keyword ends at `i` to `found`, if it is visible, and returns where to go on. */
function parseDeclaration(
	source: string,
	i: number,
	keyword: string,
	modifiers: string[],
	visible: boolean,
	doc: KDoc,
	outer: string,
	found: Declarations
): number {
	const shown = modifiers.filter((modifier) => !['public', 'final', 'override'].includes(modifier));
	const prefix = shown.map((modifier) => modifier + ' ').join('');
	i = skipSpace(source, i);

	if (keyword === 'class' || keyword === 'interface' || keyword === 'object') {
		return parseType(source, i, keyword, modifiers, visible, doc, outer, found);
	}

	if (keyword === 'constructor') {
		const end = skip(source, i);
		if (visible) {
			const params = publicParams(parseParams(source.slice(i, end)), doc);
			const name = outer.split('.').at(-1) ?? '';
			found.members.push({
				kind: 'constructor',
				name,
				receiver: '',
				modifiers: [],
				signature: callable(name, params),
				params,
				doc
			});
		}
		return end;
	}

	if (keyword === 'typealias')
		throw new Error('Type aliases are not supported yet: add them to parse.ts.');

	let typeParameters = '';
	if (source[i] === '<') {
		const end = skipTypeArguments(source, i);
		typeParameters = source.slice(i, end) + ' ';
		i = skipSpace(source, end);
	}
	// The name, after what it extends: "ObdClient.scanModules".
	const nameStart = i;
	while (/[\w.`?<]/.test(source[i])) i = source[i] === '<' ? skipTypeArguments(source, i) : i + 1;
	const fullName = source.slice(nameStart, i);
	const dot = fullName.lastIndexOf('.');
	const name = fullName.slice(dot + 1);
	const receiver = dot < 0 ? '' : fullName.slice(0, dot);

	let params: Param[] = [];
	if (keyword === 'fun') {
		const end = skip(source, i);
		params = publicParams(parseParams(source.slice(i, end)), doc);
		i = end;
	}
	let type = '';
	if (source[i] === ':') {
		const end = skipType(source, i + 1);
		type =
			': ' +
			source
				.slice(i + 1, end)
				.replace(/\s+/g, ' ')
				.trim();
		i = end;
	}
	if (visible && !FROM_ANY.has(name)) {
		const start = `${prefix}${keyword} ${typeParameters}${fullName}`;
		found.members.push({
			kind: keyword === 'fun' ? 'function' : 'property',
			name,
			receiver,
			modifiers: shown,
			signature: keyword === 'fun' ? callable(start, params, type) : start + type,
			params,
			doc
		});
	}
	return i;
}

function parseType(
	source: string,
	i: number,
	keyword: string,
	modifiers: string[],
	visible: boolean,
	doc: KDoc,
	outer: string,
	found: Declarations
): number {
	const companion = modifiers.includes('companion');
	const [simpleName, afterName] = readName(source, i);
	const name = outer ? `${outer}.${simpleName}` : simpleName;
	i = afterName;
	let typeParameters = '';
	if (source[i] === '<') {
		const end = skipTypeArguments(source, i);
		typeParameters = source.slice(i, end);
		i = end;
	}

	const header = /\s*(?:(?:public|private|internal|protected)\s+)?(?:constructor\s*)?(?=\()/y;
	header.lastIndex = i;
	const constructor = keyword === 'class' ? header.exec(source) : null;
	let params: RawParam[] | null = null;
	if (constructor) {
		i += constructor[0].length;
		const end = skip(source, i);
		params = visible ? parseParams(source.slice(i, end)) : [];
		i = end;
	}

	const supertypes: string[] = [];
	let next = skipSpace(source, i);
	if (source[next] === ':') {
		do {
			next = skipSpace(source, next + 1);
			const begin = next;
			while (/[\w.<]/.test(source[next]))
				next = source[next] === '<' ? skipTypeArguments(source, next) : next + 1;
			supertypes.push(source.slice(begin, next));
			if (source[next] === '(') next = skip(source, next);
			i = next;
			next = skipSpace(source, next);
		} while (source[next] === ',');
	}

	const isEnum = modifiers.includes('enum');
	let entries: Member[] = [];
	let body: Declarations = { types: [], members: [] };
	if (source[next] === '{') {
		i = skip(source, next);
		if (visible) {
			let inside = source.slice(next + 1, i - 1);
			if (isEnum) [entries, inside] = parseEntries(inside);
			body = parseBody(inside, companion ? outer : name);
		}
	}
	if (!visible) return i;

	if (companion) {
		// Handed to the type around it, which is being read by our caller.
		found.members.push(...body.members.map((member) => ({ ...member, receiver: 'companion' })));
		found.types.push(...body.types);
		return i;
	}

	const kind = [
		...modifiers.filter((modifier) => !['public', 'final'].includes(modifier)),
		keyword
	].join(' ');
	const constructors: Member[] = [];
	const abstract =
		keyword !== 'class' || isEnum || modifiers.includes('sealed') || modifiers.includes('abstract');
	const declared = body.members.some((member) => member.kind === 'constructor');
	if (!abstract && (constructor ? !NOT_PUBLIC.test(constructor[0]) : !declared)) {
		const shown = publicParams(params ?? [], doc);
		constructors.push({
			kind: 'constructor',
			name: simpleName,
			receiver: '',
			modifiers: [],
			signature: callable(simpleName, shown),
			params: shown,
			doc: NO_DOC
		});
	}
	const properties = (params ?? [])
		.filter((param) => param.property && param.visible)
		.map((param): Member => ({
			kind: 'property',
			name: param.name,
			receiver: '',
			modifiers: [],
			signature: `${param.property} ${param.name}: ${param.type}`,
			params: [],
			doc: param.kdoc.text ? param.kdoc : { ...NO_DOC, text: doc.params[param.name] ?? '' }
		}));

	found.types.push({
		kind,
		name,
		signature: `${kind} ${simpleName}${typeParameters}${supertypes.length ? ' : ' + supertypes.join(', ') : ''}`,
		supertypes,
		doc,
		members: [
			...constructors,
			...entries,
			...properties,
			...body.members.filter((member) => member.receiver !== 'companion')
		],
		companion: body.members
			.filter((member) => member.receiver === 'companion')
			.map((member) => ({ ...member, receiver: '' })),
		nested: body.types
	});
	return i;
}

/** The entries of an enum, and what follows them in its body. */
function parseEntries(source: string): [entries: Member[], rest: string] {
	const entries: Member[] = [];
	let doc = NO_DOC;
	let i = 0;
	while ((i = skipSpace(source, i)) < source.length && source[i] !== ';') {
		if (source[i] === '/') {
			const end = skip(source, i);
			if (source.startsWith('/**', i)) doc = parseKDoc(source.slice(i, end));
			i = end;
		} else if (source[i] === ',') {
			i++;
		} else if (/\w/.test(source[i])) {
			const [name, end] = readName(source, i);
			entries.push({
				kind: 'entry',
				name,
				receiver: '',
				modifiers: [],
				signature: name,
				params: [],
				doc
			});
			doc = NO_DOC;
			i = end;
		} else {
			// The arguments or the body of the entry before.
			i = skip(source, i);
		}
	}
	return [entries, source.slice(i + 1)];
}
