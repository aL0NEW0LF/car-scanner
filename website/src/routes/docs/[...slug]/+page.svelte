<script lang="ts">
	import DocsPage from '#lib/components/docs/docs-page.svelte';
	import Prose from '#lib/components/prose.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { site } from '#lib/data/site.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<Seo
	title="{data.title} | {data.group} | {site.name}"
	description={data.description}
	path={data.href}
/>

<DocsPage
	title={data.title}
	group={data.group}
	toc={data.toc}
	source={data.source}
	slug={data.slug}
>
	<Prose html={data.html} />

	<nav aria-label="Previous and next page" class="mt-14 flex justify-between gap-4 border-t pt-6">
		{#each [{ label: 'Previous', to: data.previous }, { label: 'Next', to: data.next }] as { label, to } (label)}
			{#if to}
				<a
					href={to.href}
					class={['group rounded-sm text-sm', label === 'Next' && 'ml-auto text-right']}
				>
					<span class="block text-muted-foreground">{label} · {to.group}</span>
					<span class="mt-0.5 block font-medium underline-offset-4 group-hover:underline">
						{to.title}
					</span>
				</a>
			{/if}
		{/each}
	</nav>
</DocsPage>
