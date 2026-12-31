<script lang="ts">
	import DocsSearch from '#lib/components/docs/docs-search.svelte';
	import DocsSidebar from '#lib/components/docs/docs-sidebar.svelte';
	import Logo from '#lib/components/logo.svelte';
	import Tile from '#lib/components/tile.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Sidebar from '#lib/components/ui/sidebar/index.js';
	import { site } from '#lib/data/site.js';
	import type { LayoutProps } from './$types';

	let { data, children }: LayoutProps = $props();
</script>

<Button href="#content" class="fixed top-3 left-3 z-60 not-focus:sr-only">
	Skip to the content
</Button>

<Sidebar.Provider class="flex-col">
	<header class="sticky top-0 z-40 border-b bg-background">
		<div class="flex h-16 items-center gap-2 docs-width">
			<Sidebar.Trigger class="-ml-2 md:hidden" aria-label="Open the navigation" />
			<a
				href="/"
				class="flex items-center gap-2.5 rounded-sm font-semibold tracking-[-0.025em] whitespace-nowrap"
			>
				<Tile class="w-8 max-sm:hidden"><Logo /></Tile>
				{site.name}
			</a>
			<Button href="/docs/" variant="ghost" size="sm" class="px-1.5 text-base font-normal">
				Docs
			</Button>
			<div class="ml-auto flex items-center gap-2">
				<Button href="/download/" variant="ghost" size="sm" class="font-normal max-[26rem]:hidden">
					Download
				</Button>
				<DocsSearch />
			</div>
		</div>
	</header>

	<div class="flex w-full flex-1 docs-width">
		<DocsSidebar modules={data.apiNavigation} />
		<main id="content" class="min-w-0 flex-1 pt-6 pb-20 md:pl-8 lg:pl-12">
			{@render children()}
		</main>
	</div>
</Sidebar.Provider>
