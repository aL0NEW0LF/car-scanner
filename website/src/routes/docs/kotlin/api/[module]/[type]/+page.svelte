<script lang="ts">
	import ApiMembers from '#lib/components/docs/api-members.svelte';
	import DocsPage from '#lib/components/docs/docs-page.svelte';
	import LinkList from '#lib/components/docs/link-list.svelte';
	import SectionHeading from '#lib/components/docs/section-heading.svelte';
	import CodeBlock from '#lib/components/markdown/code-block.svelte';
	import Markdown from '#lib/components/markdown/markdown.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { API_HREF } from '#lib/data/api.js';
	import { site } from '#lib/data/site.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const toc = $derived(
		data.sections.flatMap(({ id, title, members }) => [
			{ id, text: title, depth: 2 },
			// Overloads share a name: the first stands for all of them.
			...(members ?? [])
				.filter((member) => member.id === member.name)
				.map(({ id, name }) => ({ id, text: name, depth: 3 }))
		])
	);
</script>

<Seo
	title="{data.name} | {data.module.name} | {site.name}"
	description={data.summary || `${data.name}, a ${data.kind} of ${data.module.name}.`}
	path={data.href}
/>

<DocsPage
	title={data.name}
	path={[
		{ title: 'API reference', href: API_HREF },
		{ title: data.module.name, href: data.module.href }
	]}
	badge={data.kind}
	{toc}
	source={data.source}
>
	<CodeBlock text={data.signature.text} html={data.signature.html} class="mb-5" />
	<Markdown blocks={data.doc} />
	{#each data.sections as { id, title, members, links } (id)}
		<SectionHeading {id} {title} />
		{#if members}<ApiMembers {members} />{/if}
		{#if links}<LinkList {links} code />{/if}
	{/each}
</DocsPage>
