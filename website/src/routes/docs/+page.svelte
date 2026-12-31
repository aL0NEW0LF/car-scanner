<script lang="ts">
	import ConnectionDiagram from '#lib/components/docs/connection-diagram.svelte';
	import DocsPage from '#lib/components/docs/docs-page.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { docGroups, docHref } from '#lib/data/docs.js';
	import { site } from '#lib/data/site.js';

	const id = (title: string) => title.toLowerCase().replaceAll(' ', '-');
	const toc = docGroups.map(({ title }) => ({ id: id(title), text: title, depth: 2 }));
	const link =
		'border-b border-primary font-medium text-foreground transition-colors hover:border-foreground';
</script>

<Seo
	title="Docs | {site.name}"
	description="How to use the Car Scanner app, and how to build on its open-source OBD libraries."
	path="/docs/"
/>

<DocsPage title="Car Scanner docs" {toc} source="website/src/routes/docs/+page.svelte">
	<div class="leading-7 text-muted-foreground">
		<p>
			Car Scanner reads your car through a small adapter in its OBD port. To start,
			<a href={docHref('install')} class={link}>install the app and connect</a>. You don't need an
			adapter to look around: the app has demo cars.
		</p>
		<ConnectionDiagram />
		<p>
			The app is built on an open-source library, which you can use in your own projects:
			<a href={docHref('kotlin')} class={link}>install the Kotlin library</a>.
		</p>
	</div>

	{#each docGroups as { title, pages, links } (title)}
		<h2 id={id(title)} class="mt-12 mb-4 text-2xl font-semibold tracking-[-0.025em]">{title}</h2>
		<ul class="space-y-3">
			{#each pages as page (page.slug)}
				<li class="text-muted-foreground">
					<a href={docHref(page.slug)} class={link}>{page.title}</a>
					<span class="mt-1 block text-sm">{page.description}</span>
				</li>
			{/each}
			{#each links ?? [] as { title: name, href } (href)}
				<li class="text-muted-foreground">
					<a {href} rel="external" class={link}>{name}</a>
					<span class="mt-1 block text-sm">
						Every public class and function of the latest release.
					</span>
				</li>
			{/each}
		</ul>
	{/each}
</DocsPage>
