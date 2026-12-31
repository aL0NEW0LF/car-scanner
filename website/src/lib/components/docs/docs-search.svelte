<script lang="ts">
	import SearchIcon from '@lucide/svelte/icons/search';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Command from '#lib/components/ui/command/index.js';
	import * as Kbd from '#lib/components/ui/kbd/index.js';
	import { loadDocTexts, searchDocs, type DocText } from '#lib/search.js';

	let open = $state(false);
	let query = $state('');
	let texts = $state.raw<DocText[] | null>(null);
	let failed = $state(false);

	const results = $derived(searchDocs(texts ?? [], query));

	function setOpen(value: boolean) {
		open = value;
		if (!value) return;
		query = '';
		failed = false;
		loadDocTexts().then(
			(loaded) => (texts = loaded),
			() => (failed = true)
		);
	}

	function shortcut(event: KeyboardEvent) {
		if (event.key.toLowerCase() !== 'k' || !(event.ctrlKey || event.metaKey)) return;
		event.preventDefault();
		setOpen(!open);
	}
</script>

<svelte:window onkeydown={shortcut} />

<Button
	variant="outline"
	size="sm"
	class="font-normal text-muted-foreground max-sm:size-9 max-sm:border-transparent max-sm:px-0"
	aria-label="Search the docs"
	onclick={() => setOpen(true)}
>
	<SearchIcon />
	<span class="max-sm:hidden">Search</span>
	<Kbd.Root class="ml-3 max-sm:hidden">Ctrl K</Kbd.Root>
</Button>

<Command.Dialog
	bind:open={() => open, setOpen}
	title="Search the docs"
	description="Type to search the guides and the API reference."
	shouldFilter={false}
	class="sm:max-w-xl"
>
	<Command.Input bind:value={query} placeholder="Search the docs" />
	<Command.List class="max-h-[55vh]">
		{#if failed}
			<p class="py-6 text-center text-sm text-muted-foreground">
				The search couldn't be loaded. Check your connection and try again.
			</p>
		{:else if query.trim() && texts}
			<Command.Empty>Nothing found for "{query}".</Command.Empty>
		{/if}
		{#each results as { title, group, href, excerpt } (href)}
			<Command.LinkItem {href} value={href} onSelect={() => setOpen(false)}>
				<div class="min-w-0 py-0.5">
					<span class="font-medium">{title}</span>
					<span class="ml-1 text-xs text-muted-foreground">{group}</span>
					<span class="block truncate text-xs text-muted-foreground">{excerpt}</span>
				</div>
			</Command.LinkItem>
		{/each}
	</Command.List>
</Command.Dialog>
