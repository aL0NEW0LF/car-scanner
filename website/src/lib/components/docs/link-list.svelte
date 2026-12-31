<script lang="ts">
	import * as Item from '#lib/components/ui/item/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';

	type Props = {
		links: { name: string; href: string; kind?: string; summary: string }[];
		/** For names of types and functions. */
		code?: boolean;
	};
	let { links, code = false }: Props = $props();
</script>

<Item.Group class="my-4 gap-0 overflow-hidden rounded-lg border">
	{#each links as { name, href, kind, summary } (href)}
		<!-- Not one big link: a summary can have links of its own. -->
		<Item.Root
			role="listitem"
			class="relative rounded-none border-0 border-t border-border px-4 py-3 first:border-t-0 hover:bg-muted/50"
		>
			<Item.Content class="min-w-0">
				<Item.Title class="wrap-anywhere">
					<a
						{href}
						class={[
							'text-foreground after:absolute after:inset-0',
							code && 'font-mono text-[0.8125rem]'
						]}
					>
						{name}
					</a>
				</Item.Title>
				{#if summary}
					<!-- Made from this repository's own comments when the site is built. -->
					<!-- eslint-disable-next-line svelte/no-at-html-tags -->
					<Item.Description class="line-clamp-none">{@html summary}</Item.Description>
				{/if}
			</Item.Content>
			{#if kind}
				<Item.Actions class="self-start"><Badge variant="outline">{kind}</Badge></Item.Actions>
			{/if}
		</Item.Root>
	{/each}
</Item.Group>
