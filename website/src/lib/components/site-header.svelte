<script lang="ts">
	import { REPO_URL, site } from '#lib/data/site.js';
	import GithubIcon from './icons/github.svelte';
	import Logo from './logo.svelte';
	import Tile from './tile.svelte';
	import { Button } from '#lib/components/ui/button/index.js';

	const links = [
		{ label: 'Features', href: '/#features', class: 'max-sm:hidden' },
		{ label: 'Docs', href: '/docs/', class: '' },
		{ label: 'Download', href: '/download/', class: 'max-[26rem]:hidden' }
	];

	let scrollY = $state(0);
</script>

<svelte:window bind:scrollY />

<header
	class={[
		'sticky top-0 z-50 border-b bg-background transition-colors duration-300',
		scrollY > 12 ? 'border-border' : 'border-transparent'
	]}
>
	<div class="flex h-15 items-center justify-between gap-4 gutter">
		<a
			href="/"
			class="flex items-center gap-2.5 rounded-sm font-semibold tracking-[-0.025em] whitespace-nowrap"
		>
			<Tile class="w-8"><Logo /></Tile>
			{site.name}
		</a>

		<nav aria-label="Main" class="-mr-3 flex items-center">
			{#each links as { label, href, class: hidden } (label)}
				<Button {href} variant="ghost" size="sm" class={['text-[0.8125rem] font-normal', hidden]}>
					{label}
				</Button>
			{/each}
			<Button href={REPO_URL} variant="ghost" size="sm" class="text-[0.8125rem] text-foreground">
				<GithubIcon /><span class="max-[26rem]:sr-only">GitHub</span>
			</Button>
		</nav>
	</div>
</header>
