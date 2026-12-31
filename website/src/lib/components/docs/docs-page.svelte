<script lang="ts">
	import ChevronIcon from '@lucide/svelte/icons/chevron-down';
	import type { ComponentProps, Snippet } from 'svelte';
	import DocsToc from './docs-toc.svelte';

	type Props = ComponentProps<typeof DocsToc> & {
		title: string;
		/** Group in the navigation, above the title. */
		group?: string;
		children: Snippet;
	};
	let { title, group, children, ...toc }: Props = $props();
</script>

<div class="xl:grid xl:grid-cols-[minmax(0,1fr)_15.5rem] xl:gap-12">
	<div class="mx-auto w-full max-w-168 min-w-0">
		<details class="group mb-6 rounded-lg border px-4 xl:hidden">
			<summary
				class="flex cursor-pointer list-none items-center justify-between py-3 text-sm font-semibold [&::-webkit-details-marker]:hidden"
			>
				On this page
				<ChevronIcon
					class="size-4 text-muted-foreground transition-transform group-open:rotate-180"
				/>
			</summary>
			<div class="pb-4"><DocsToc {...toc} /></div>
		</details>

		<article>
			{#if group}<p class="mb-1.5 text-sm text-muted-foreground">{group}</p>{/if}
			<h1 class="mb-5 text-[2.25rem] leading-[1.15] font-medium tracking-[-0.035em] text-balance">
				{title}
			</h1>
			{@render children()}
		</article>
	</div>

	<aside
		class="sticky top-16 max-h-[calc(100dvh-4rem)] self-start overflow-y-auto pt-2 pb-10 max-xl:hidden"
	>
		<DocsToc {...toc} />
	</aside>
</div>
