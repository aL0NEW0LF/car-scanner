<script lang="ts">
	import ChevronIcon from '@lucide/svelte/icons/chevron-down';
	import type { Snippet } from 'svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import * as Breadcrumb from '#lib/components/ui/breadcrumb/index.js';
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import type { TocEntry } from '#lib/data/blocks.js';
	import { cn } from '#lib/utils.js';
	import DocsToc from './docs-toc.svelte';

	type Props = {
		toc: TocEntry[];
		/** The page's file in the repository. */
		source: string;
		/** The page's address, if it can be copied as Markdown. */
		copyHref?: string;
		title: string;
		/** Where the page is, above its title. */
		path?: { title: string; href?: string }[];
		/** What kind of thing the page is about, next to its title. */
		badge?: string;
		children: Snippet;
	};
	let { title, path = [], badge, toc, source, copyHref, children }: Props = $props();
</script>

<div class="xl:grid xl:grid-cols-[minmax(0,1fr)_15.5rem] xl:gap-12">
	<div class="mx-auto w-full max-w-168 min-w-0">
		<Collapsible.Root class="group/toc mb-6 rounded-lg border xl:hidden">
			<Collapsible.Trigger
				class="flex w-full items-center justify-between px-4 py-3 text-sm font-semibold"
			>
				On this page
				<ChevronIcon
					class="size-4 text-muted-foreground transition-transform group-data-open/toc:rotate-180"
				/>
			</Collapsible.Trigger>
			<Collapsible.Content class="px-4 pb-3">
				<DocsToc {toc} {source} {copyHref} />
			</Collapsible.Content>
		</Collapsible.Root>

		<article>
			{#if path.length > 0}
				<Breadcrumb.Root class="mb-2">
					<Breadcrumb.List>
						{#each path as { title, href }, i (title)}
							{#if i > 0}<Breadcrumb.Separator />{/if}
							<Breadcrumb.Item>
								{#if href}<Breadcrumb.Link {href}>{title}</Breadcrumb.Link>{:else}{title}{/if}
							</Breadcrumb.Item>
						{/each}
					</Breadcrumb.List>
				</Breadcrumb.Root>
			{/if}
			<h1
				class={cn(
					'mb-5 flex flex-wrap items-center gap-x-3.5 gap-y-2 text-[2.25rem] leading-[1.15] font-medium tracking-[-0.035em] text-balance',
					badge && 'wrap-anywhere'
				)}
			>
				{title}
				{#if badge}<Badge variant="secondary" class="tracking-normal">{badge}</Badge>{/if}
			</h1>
			<div class="text-muted-foreground">{@render children()}</div>
		</article>
	</div>

	<aside
		class="sticky top-16 max-h-[calc(100dvh-4rem)] [scrollbar-width:thin] self-start overflow-y-auto pt-2 pb-10 max-xl:hidden"
	>
		{#if toc.length > 0}<p class="mb-3 text-sm font-semibold">On this page</p>{/if}
		<DocsToc {toc} {source} {copyHref} />
	</aside>
</div>
