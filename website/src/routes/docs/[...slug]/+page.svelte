<script lang="ts">
	import DocsPage from '#lib/components/docs/docs-page.svelte';
	import Markdown from '#lib/components/markdown/markdown.svelte';
	import Seo from '#lib/components/seo.svelte';
	import * as Item from '#lib/components/ui/item/index.js';
	import { site } from '#lib/data/site.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const neighbours = $derived([
		{ label: 'Previous', to: data.previous },
		{ label: 'Next', to: data.next }
	]);
</script>

<Seo
	title="{data.title} | {data.group} | {site.name}"
	description={data.description}
	path={data.href}
/>

<DocsPage
	title={data.title}
	path={[{ title: data.group }]}
	toc={data.toc}
	source={data.source}
	copyHref={data.href}
>
	<Markdown blocks={data.blocks} />

	<nav aria-label="Previous and next page" class="mt-14 grid gap-3 sm:grid-cols-2">
		{#each neighbours as { label, to } (label)}
			{#if to}
				<Item.Root variant="outline" class={label === 'Next' ? 'text-right sm:col-start-2' : ''}>
					{#snippet child({ props })}
						<a href={to.href} {...props}>
							<Item.Content class={label === 'Next' ? 'items-end' : ''}>
								<Item.Description>{label} · {to.group}</Item.Description>
								<Item.Title class="text-foreground">{to.title}</Item.Title>
							</Item.Content>
						</a>
					{/snippet}
				</Item.Root>
			{/if}
		{/each}
	</nav>
</DocsPage>
