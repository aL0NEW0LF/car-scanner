<script lang="ts">
	import ApiMembers from '#lib/components/docs/api-members.svelte';
	import DocsPage from '#lib/components/docs/docs-page.svelte';
	import LinkList from '#lib/components/docs/link-list.svelte';
	import SectionHeading from '#lib/components/docs/section-heading.svelte';
	import Markdown from '#lib/components/markdown/markdown.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { API_HREF } from '#lib/data/api.js';
	import { site } from '#lib/data/site.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const toc = $derived([
		{ id: 'types', text: 'Types', depth: 2 },
		...(data.functions.length > 0 ? [{ id: 'functions', text: 'Functions', depth: 2 }] : []),
		...data.functions.map(({ id, name }) => ({ id, text: name, depth: 3 }))
	]);
</script>

<Seo
	title="{data.name} | Kotlin API reference | {site.name}"
	description="The public types and functions of {data.name}, a module of the Kotlin OBD library."
	path={data.href}
/>

<DocsPage
	title={data.name}
	path={[{ title: 'API reference', href: API_HREF }]}
	badge="module"
	{toc}
	source={data.source}
>
	<Markdown blocks={data.doc} />
	<SectionHeading id="types" title="Types" />
	<LinkList links={data.types} code />
	{#if data.functions.length > 0}
		<SectionHeading id="functions" title="Functions" />
		<ApiMembers members={data.functions} />
	{/if}
</DocsPage>
