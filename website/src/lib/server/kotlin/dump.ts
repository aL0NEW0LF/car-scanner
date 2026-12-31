import type { Declarations, Member, TypeDeclaration } from './parse.js';

/** Written by the compiler for every data class or enum class. */
const GENERATED = /^(?:component\d+|copy|equals|hashCode|toString|values|valueOf|getEntries)$/;

/**
 * Compares what was read from a module's sources with its public API as recorded from the compiled classes
 * (`api/<module>.api`, which the library's `checkKotlinAbi` keeps right). Returns what differs.
 */
export function compareWithDump(declarations: Declarations, dump: string): string[] {
	const { names: recorded, hiddenConstructors } = readDump(dump);
	const read = new Set<string>();

	const addMembers = (type: string, members: Member[]) => {
		for (const { kind, name } of members) {
			if (kind === 'constructor') read.add(`${type}.<init>`);
			else if (kind === 'property') read.add(`${type}.${name}`);
			else if (!GENERATED.test(name)) read.add(`${type}.${name}`);
		}
	};
	const addType = (type: TypeDeclaration) => {
		read.add(type.name);
		addMembers(type.name, [...type.members, ...type.companion]);
		type.nested.forEach(addType);
	};
	declarations.types.forEach(addType);
	addMembers('', declarations.members);

	return [
		...[...recorded]
			.filter((name) => !read.has(name))
			.map((name) => `not found in the sources: ${name}`),
		...[...read]
			.filter((name) => !recorded.has(name) && !hiddenConstructors.has(name))
			.map((name) => `not in the recorded API: ${name}`)
	];
}

/** Names of the public types and members, as they are written in Kotlin. */
function readDump(dump: string) {
	const names = new Set<string>();
	/** A constructor that takes a Duration is only recorded as a synthetic one. */
	const hiddenConstructors = new Set<string>();
	let type = '';
	for (const line of dump.replaceAll('\r\n', '\n').split('\n')) {
		const declared = /^public .*?\bclass (\S+)/.exec(line);
		if (declared) {
			const binaryName = declared[1].split('/').at(-1) ?? '';
			// Top-level functions are in a class named after their file. The companion's members are the type's here.
			const isFile = /Kt$/.test(binaryName);
			type = isFile ? '' : binaryName.replace(/\$Companion$/, '').replaceAll('$', '.');
			if (!isFile) names.add(type);
			continue;
		}
		if (/ synthetic fun <init> /.test(line)) hiddenConstructors.add(`${type}.<init>`);
		if (!line.startsWith('\tpublic ') || / synthetic /.test(line)) continue;
		const field = / field (\S+) /.exec(line);
		if (field) {
			if (field[1] !== 'Companion' && field[1] !== 'INSTANCE') names.add(`${type}.${field[1]}`);
			continue;
		}
		const method = / fun (\S+) \(/.exec(line);
		if (!method) continue;
		// Functions with a Duration get a suffix: "send-dWUq8MI".
		const name = method[1].replace(/-[\w-]{7}$/, '');
		if (GENERATED.test(name)) continue;
		const accessor = /^(?:get|set)([A-Z].*)$/.exec(name);
		names.add(`${type}.${accessor ? decapitalize(accessor[1]) : name}`);
	}
	return { names, hiddenConstructors };
}

/** The property behind an accessor. One in capitals, such as a constant, keeps them. */
function decapitalize(name: string): string {
	return /^[A-Z\d_]+$/.test(name) && name.length > 1 ? name : name[0].toLowerCase() + name.slice(1);
}
