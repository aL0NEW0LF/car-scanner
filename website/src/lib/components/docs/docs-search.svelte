<script lang="ts">
	import SearchIcon from '@lucide/svelte/icons/search';
	import { Button } from '#lib/components/ui/button/index.js';
	import { loadDocTexts, searchDocs, type DocText } from '#lib/search.js';

	let dialog: HTMLDialogElement;
	let query = $state('');
	let texts = $state.raw<DocText[]>([]);
	let failed = $state(false);
	let selected = $state(0);

	const results = $derived(searchDocs(texts, query));

	function open() {
		dialog.showModal();
		failed = false;
		loadDocTexts().then(
			(loaded) => (texts = loaded),
			() => (failed = true)
		);
	}

	function shortcut(event: KeyboardEvent) {
		if (event.key.toLowerCase() !== 'k' || !(event.ctrlKey || event.metaKey)) return;
		event.preventDefault();
		if (!dialog.open) open();
	}

	function choose(event: KeyboardEvent) {
		if (event.key === 'ArrowDown') selected = Math.min(selected + 1, results.length - 1);
		else if (event.key === 'ArrowUp') selected = Math.max(selected - 1, 0);
		else if (event.key === 'Enter' && results[selected]) {
			dialog.querySelectorAll('a')[selected].click();
		} else return;
		event.preventDefault();
	}
</script>

<svelte:window onkeydown={shortcut} />

<Button
	variant="ghost"
	size="icon-sm"
	aria-label="Search the docs"
	title="Search (Ctrl+K)"
	onclick={open}
>
	<SearchIcon class="size-[1.125rem]" />
</Button>

<dialog
	bind:this={dialog}
	aria-label="Search the docs"
	class="mx-auto mt-[12vh] w-[min(36rem,calc(100vw-2rem))] overflow-hidden rounded-xl border border-edge bg-popover text-foreground backdrop:bg-black/70"
	onclick={(event) => event.target === dialog && dialog.close()}
	onclose={() => (query = '')}
>
	<input
		bind:value={query}
		type="search"
		placeholder="Search the docs"
		aria-label="Search the docs"
		autocomplete="off"
		class="w-full bg-transparent px-4 py-3.5 outline-none placeholder:text-faint"
		oninput={() => (selected = 0)}
		onkeydown={choose}
	/>
	<div aria-live="polite">
		{#if failed}
			<p class="border-t px-4 py-3.5 text-sm text-muted-foreground">
				The search couldn't be loaded. Check your connection and try again.
			</p>
		{:else if query.trim() && texts.length > 0 && results.length === 0}
			<p class="border-t px-4 py-3.5 text-sm text-muted-foreground">Nothing found for "{query}".</p>
		{/if}
	</div>
	{#if results.length > 0}
		<ul class="max-h-[55vh] overflow-y-auto border-t p-1.5">
			{#each results as { title, group, href, excerpt }, i (href)}
				<li>
					<a
						{href}
						class={['block rounded-lg px-3 py-2.5', i === selected && 'bg-muted']}
						onpointermove={() => (selected = i)}
						onclick={() => dialog.close()}
					>
						<span class="text-sm font-medium">{title}</span>
						<span class="ml-1.5 text-xs text-muted-foreground">{group}</span>
						<span class="mt-0.5 block truncate text-xs text-muted-foreground">{excerpt}</span>
					</a>
				</li>
			{/each}
		</ul>
	{/if}
</dialog>
