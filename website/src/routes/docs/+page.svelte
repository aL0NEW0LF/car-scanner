<script lang="ts">
	import ConnectionDiagram from '#lib/components/docs/connection-diagram.svelte';
	import DocsPage from '#lib/components/docs/docs-page.svelte';
	import LinkList from '#lib/components/docs/link-list.svelte';
	import SectionHeading from '#lib/components/docs/section-heading.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { API_HREF } from '#lib/data/api.js';
	import { docGroups, docHref } from '#lib/data/docs.js';
	import { site } from '#lib/data/site.js';

	const groups = docGroups.map(({ title, pages }) => ({
		title,
		id: title.toLowerCase().replaceAll(' ', '-'),
		links: [
			...pages.map(({ slug, title, description }) => ({
				name: title,
				href: docHref(slug),
				summary: description
			})),
			...(title === 'Kotlin library'
				? [{ name: 'API reference', href: API_HREF, summary: 'Every public type and function.' }]
				: [])
		]
	}));
	const toc = groups.map(({ id, title }) => ({ id, text: title, depth: 2 }));
</script>

<Seo
	title="Docs | {site.name}"
	description="How to use the Car Scanner app, and how to build on its open-source OBD libraries."
	path="/docs/"
/>

<DocsPage title="Car Scanner docs" {toc} source="website/src/lib/data/docs.ts">
	<p class="leading-7">
		Car Scanner reads your car through a small adapter in its OBD port. To start,
		<a href={docHref('install')} class="text-link">install the app and connect</a>. You don't need
		an adapter to look around: the app has demo cars.
	</p>
	<ConnectionDiagram />
	<p class="leading-7">
		The app is built on an open-source library, which you can use in your own projects:
		<a href={docHref('kotlin')} class="text-link">install the Kotlin library</a>.
	</p>

	{#each groups as { id, title, links } (id)}
		<SectionHeading {id} {title} />
		<LinkList {links} />
	{/each}
</DocsPage>
