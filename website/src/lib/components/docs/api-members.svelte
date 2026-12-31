<script lang="ts">
	import CodeBlock from '#lib/components/markdown/code-block.svelte';
	import Markdown from '#lib/components/markdown/markdown.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import type { ApiMember } from '#lib/data/api.js';

	let { members }: { members: ApiMember[] } = $props();
</script>

<!-- The HTML is made from the library's own comments when the site is built. -->
<!-- eslint-disable svelte/no-at-html-tags -->
{#snippet rows(title: string, list: { name: string; html: string }[], code: boolean)}
	<div class="my-4 overflow-hidden rounded-lg border">
		<Table.Root class="text-[0.8125rem]">
			<Table.Header>
				<Table.Row class="hover:bg-transparent">
					<Table.Head class="px-3.5" colspan={2}>{title}</Table.Head>
				</Table.Row>
			</Table.Header>
			<Table.Body>
				{#each list as { name, html }, i (i)}
					<Table.Row class="hover:bg-transparent">
						<Table.Cell class="w-0 px-3.5 py-2.5 align-top">
							{#if code}<code class="inline-code">{name}</code>{:else}{@html name}{/if}
						</Table.Cell>
						<Table.Cell class="px-3.5 py-2.5 align-top leading-relaxed whitespace-normal">
							{@html html}
						</Table.Cell>
					</Table.Row>
				{/each}
			</Table.Body>
		</Table.Root>
	</div>
{/snippet}

{#each members as { id, name, labels, signature, doc, params, returns, throws }, i (id)}
	{#if i > 0}<Separator class="my-7" />{/if}
	<h3
		{id}
		class="mb-3 flex flex-wrap items-center gap-2.5 text-[1.0625rem] font-semibold text-foreground"
	>
		<a
			href="#{id}"
			class="font-mono text-[0.9375rem] wrap-anywhere decoration-faint underline-offset-4 hover:underline"
		>
			{name}
		</a>
		{#each labels as label (label)}<Badge variant="secondary">{label}</Badge>{/each}
	</h3>
	<CodeBlock text={signature.text} html={signature.html} class="mb-4" />
	<Markdown blocks={doc} />
	{#if params.length > 0}{@render rows('Parameters', params, true)}{/if}
	{#if returns}
		<p class="my-4 leading-7">
			<strong class="font-semibold text-foreground">Returns</strong>
			{@html returns}
		</p>
	{/if}
	{#if throws.length > 0}
		{@render rows(
			'Throws',
			throws.map(({ type, html }) => ({ name: type, html })),
			false
		)}
	{/if}
{/each}
