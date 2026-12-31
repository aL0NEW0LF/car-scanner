<script lang="ts">
	import CopyIcon from '@lucide/svelte/icons/copy';
	import GithubIcon from '#lib/components/icons/github.svelte';
	import { REPO_URL } from '#lib/data/site.js';
	import { loadDocTexts } from '#lib/search.js';

	type Props = {
		toc: { id: string; text: string; depth: number }[];
		/** The page's file in the repository. */
		source: string;
		/** Leave it out for a page that isn't Markdown. */
		slug?: string;
	};
	let { toc, source, slug }: Props = $props();

	let copyLabel = $state('Copy as Markdown');
	let active = $state('');

	async function copy() {
		try {
			const text = (await loadDocTexts()).find((page) => page.slug === slug);
			if (!text) throw new Error(`No text for ${slug}`);
			await navigator.clipboard.writeText(`# ${text.title}\n\n${text.markdown}\n`);
			copyLabel = 'Copied';
		} catch {
			copyLabel = "Couldn't copy";
		}
		setTimeout(() => (copyLabel = 'Copy as Markdown'), 2000);
	}

	/** The last heading that has scrolled past the header is the one being read. */
	function follow() {
		const headings = toc
			.map(({ id }) => document.getElementById(id))
			.filter((node) => node !== null);
		const read = headings.filter((node) => node.getBoundingClientRect().top < 130);
		active = read.at(-1)?.id ?? '';
	}
</script>

<svelte:window onscroll={follow} />

{#if toc.length > 0}
	<nav aria-label="On this page">
		<p class="mb-3 text-sm font-semibold max-xl:hidden">On this page</p>
		<ul class="text-sm">
			{#each toc as { id, text, depth } (id)}
				<li class={{ 'pl-3': depth === 3 }}>
					<a
						href="#{id}"
						aria-current={active === id ? 'location' : undefined}
						class="block rounded-sm py-1.5 text-muted-foreground transition-colors hover:text-foreground aria-[current=location]:text-foreground"
					>
						{text}
					</a>
				</li>
			{/each}
		</ul>
	</nav>
{/if}

<div
	class={[
		'flex flex-col items-start gap-1 text-sm text-muted-foreground',
		toc.length > 0 && 'mt-5 border-t pt-4'
	]}
>
	<a
		href="{REPO_URL}/edit/main/{source}"
		class="flex items-center gap-2.5 rounded-sm py-1.5 transition-colors hover:text-foreground"
	>
		<GithubIcon class="size-4" />Edit on GitHub
	</a>
	{#if slug}
		<button
			type="button"
			class="flex items-center gap-2.5 rounded-sm py-1.5 transition-colors hover:text-foreground"
			onclick={copy}
		>
			<CopyIcon class="size-4" /><span aria-live="polite">{copyLabel}</span>
		</button>
	{/if}
</div>
