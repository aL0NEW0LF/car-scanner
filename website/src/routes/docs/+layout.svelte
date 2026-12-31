<script lang="ts">
	import MenuIcon from '@lucide/svelte/icons/menu';
	import XIcon from '@lucide/svelte/icons/x';
	import { afterNavigate } from '$app/navigation';
	import DocsNav from '#lib/components/docs/docs-nav.svelte';
	import DocsSearch from '#lib/components/docs/docs-search.svelte';
	import Logo from '#lib/components/logo.svelte';
	import Tile from '#lib/components/tile.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { site } from '#lib/data/site.js';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	let drawer: HTMLDialogElement;
	afterNavigate(() => drawer.close());
</script>

<a
	href="#content"
	class="sr-only z-60 rounded-lg bg-primary px-4 py-2 focus:not-sr-only focus:fixed focus:top-3 focus:left-3"
>
	Skip to the content
</a>

<header class="sticky top-0 z-50 border-b bg-background">
	<div class="flex h-16 items-center gap-2 docs-width">
		<Button
			variant="ghost"
			size="icon-sm"
			class="-ml-2 lg:hidden"
			aria-label="Open the navigation"
			onclick={() => drawer.showModal()}
		>
			<MenuIcon class="size-5" />
		</Button>
		<a
			href="/"
			class="flex items-center gap-2.5 rounded-sm font-semibold tracking-[-0.025em] whitespace-nowrap"
		>
			<Tile class="w-8 max-sm:hidden"><Logo /></Tile>
			{site.name}
		</a>
		<a
			href="/docs/"
			class="rounded-sm text-muted-foreground transition-colors hover:text-foreground"
		>
			Docs
		</a>
		<div class="ml-auto flex items-center gap-1">
			<a
				href="/download/"
				class="rounded-sm px-3 py-2 text-sm text-muted-foreground transition-colors hover:text-foreground max-[26rem]:hidden"
			>
				Download
			</a>
			<DocsSearch />
		</div>
	</div>
</header>

<dialog
	bind:this={drawer}
	aria-label="Documentation"
	class="m-0 h-dvh max-h-none w-72 max-w-[85vw] overflow-y-auto border-r bg-background p-4 text-foreground backdrop:bg-black/70"
	onclick={(event) => event.target === drawer && drawer.close()}
>
	<Button
		variant="ghost"
		size="icon-sm"
		class="mb-2"
		aria-label="Close the navigation"
		onclick={() => drawer.close()}
	>
		<XIcon class="size-5" />
	</Button>
	<DocsNav />
</dialog>

<div class="docs-width lg:grid lg:grid-cols-[17.5rem_minmax(0,1fr)]">
	<aside
		class="sticky top-16 h-[calc(100dvh-4rem)] [scrollbar-width:thin] [scrollbar-color:var(--muted)_transparent] overflow-y-auto pt-4 pr-6 pb-10 max-lg:hidden"
	>
		<DocsNav />
	</aside>
	<main id="content" class="min-w-0 pt-6 pb-20 lg:pl-8">{@render children()}</main>
</div>
