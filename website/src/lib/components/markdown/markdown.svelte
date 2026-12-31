<script lang="ts">
	import InfoIcon from '@lucide/svelte/icons/info';
	import type { Block } from '#lib/data/blocks.js';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import CodeBlock from './code-block.svelte';
	import Markdown from './markdown.svelte';

	let { blocks }: { blocks: Block[] } = $props();
</script>

<!-- The HTML in the blocks is made from this repository's own Markdown when the site is built. -->
<!-- eslint-disable svelte/no-at-html-tags -->
{#each blocks as block, i (i)}
	{#if block.type === 'heading'}
		<svelte:element
			this={`h${block.depth}`}
			id={block.id}
			class={[
				'font-semibold text-balance text-foreground first:mt-0',
				block.depth === 2
					? 'mt-12 mb-4 text-2xl leading-tight tracking-[-0.025em]'
					: 'mt-8 mb-3 text-[1.0625rem] tracking-[-0.01em]'
			]}
		>
			<a href="#{block.id}" class="decoration-faint underline-offset-4 hover:underline">
				{@html block.html}
			</a>
		</svelte:element>
	{:else if block.type === 'paragraph'}
		<p class="my-4 leading-7 wrap-break-word first:mt-0 last:mb-0">{@html block.html}</p>
	{:else if block.type === 'list'}
		<svelte:element
			this={block.ordered ? 'ol' : 'ul'}
			class={[
				'my-4 space-y-2 pl-6 marker:text-faint',
				block.ordered ? 'list-decimal' : 'list-disc'
			]}
		>
			{#each block.items as item, j (j)}
				<li class="pl-1"><Markdown blocks={item} /></li>
			{/each}
		</svelte:element>
	{:else if block.type === 'table'}
		<div class="my-5 overflow-hidden rounded-lg border">
			<Table.Root class="text-[0.8125rem]">
				<Table.Header>
					<Table.Row class="hover:bg-transparent">
						{#each block.head as cell, j (j)}
							<Table.Head class="px-3.5">{@html cell}</Table.Head>
						{/each}
					</Table.Row>
				</Table.Header>
				<Table.Body>
					{#each block.rows as row, j (j)}
						<Table.Row class="hover:bg-transparent">
							{#each row as cell, k (k)}
								<Table.Cell
									class="px-3.5 py-3 align-top leading-relaxed whitespace-normal first:min-w-32"
								>
									{@html cell}
								</Table.Cell>
							{/each}
						</Table.Row>
					{/each}
				</Table.Body>
			</Table.Root>
		</div>
	{:else if block.type === 'code'}
		<CodeBlock text={block.text} html={block.html} class="my-4" />
	{:else}
		<Alert.Root role="note" class="my-5 px-4 py-3">
			<InfoIcon class="text-azure" />
			<Alert.Description><Markdown blocks={block.blocks} /></Alert.Description>
		</Alert.Root>
	{/if}
{/each}
