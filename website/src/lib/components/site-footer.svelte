<script lang="ts">
	import { REPO_URL, site } from '#lib/data/site.js';
	import Logo from './logo.svelte';
	import Tile from './tile.svelte';

	const links = [
		{ label: 'Docs', href: '/docs/' },
		{ label: 'Kotlin library', href: '/docs/kotlin/' },
		{ label: 'Privacy', href: '/privacy/' },
		{ label: 'Source code', href: REPO_URL },
		{ label: 'Roadmap', href: `${REPO_URL}/blob/main/ROADMAP.md` },
		{ label: 'Report a problem', href: `${REPO_URL}/issues/new/choose` }
	];
</script>

<footer class="mt-32 border-t">
	<div
		class="flex flex-col gap-x-6 gap-y-7 gutter py-10 text-[0.8125rem] text-muted-foreground md:flex-row md:items-center md:justify-between"
	>
		<p class="flex items-center gap-2.5">
			<Tile class="w-6"><Logo /></Tile>
			{site.name}, open source under the Apache License 2.0
		</p>
		<ul class="flex flex-wrap gap-x-5 gap-y-3">
			{#each links as { label, href } (label)}
				<li>
					<a {href} class="rounded-sm transition-colors hover:text-foreground">{label}</a>
				</li>
			{/each}
		</ul>
	</div>
</footer>
