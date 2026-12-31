<script lang="ts">
	import CopyIcon from '@lucide/svelte/icons/copy';
	import GithubIcon from '#lib/components/icons/github.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import type { TocEntry } from '#lib/data/blocks.js';
	import { REPO_URL } from '#lib/data/site.js';
	import { loadDocTexts } from '#lib/search.js';

	type Props = {
		toc: TocEntry[];
		/** The page's file in the repository. */
		source: string;
		/** Whether the page can be copied as Markdown: its address, which finds its text. */
		copyHref?: string;
	};
	let { toc, source, copyHref }: Props = $props();

	const COPY = 'Copy as Markdown';
	let copyLabel = $state(COPY);
	let active = $state('');

	async function copy() {
		try {
			const text = (await loadDocTexts()).find((page) => page.href === copyHref);
			if (!text) throw new Error(`No text for ${copyHref}`);
			await navigator.clipboard.writeText(`# ${text.title}\n\n${text.markdown}\n`);
			copyLabel = 'Copied';
		} catch {
			copyLabel = "Couldn't copy";
		}
		setTimeout(() => (copyLabel = COPY), 2000);
	}

	/** The last heading that has scrolled past the header is the one being read. */
	function follow() {
		const headings = toc
			.map(({ id }) => document.getElementById(id))
			.filter((node) => node !== null);
		active = headings.filter((node) => node.getBoundingClientRect().top < 130).at(-1)?.id ?? '';
	}

	const action = 'h-8 gap-2.5 px-0! hover:bg-transparent font-normal';
</script>

<svelte:window onscroll={follow} />

{#if toc.length > 0}
	<nav aria-label="On this page">
		<ul class="text-sm">
			{#each toc as { id, text, depth } (id)}
				<li class={{ 'pl-3': depth === 3 }}>
					<a
						href="#{id}"
						aria-current={active === id ? 'location' : undefined}
						class="block rounded-sm py-1.5 wrap-break-word text-muted-foreground transition-colors hover:text-foreground aria-[current=location]:text-foreground"
					>
						{text}
					</a>
				</li>
			{/each}
		</ul>
	</nav>
	<Separator class="my-4" />
{/if}

<div class="flex flex-col items-start">
	{#if source.endsWith('.md')}
		<Button href="{REPO_URL}/edit/main/{source}" variant="ghost" size="sm" class={action}>
			<GithubIcon />Edit on GitHub
		</Button>
	{:else}
		<Button href="{REPO_URL}/blob/main/{source}" variant="ghost" size="sm" class={action}>
			<GithubIcon />Source on GitHub
		</Button>
	{/if}
	{#if copyHref}
		<Button variant="ghost" size="sm" class={action} onclick={copy}>
			<CopyIcon /><span aria-live="polite">{copyLabel}</span>
		</Button>
	{/if}
</div>
