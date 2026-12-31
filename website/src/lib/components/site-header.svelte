<script lang="ts">
	import { REPO_URL, site } from '#lib/data/site.js';
	import GithubIcon from './icons/github.svelte';
	import Logo from './logo.svelte';
	import Tile from './tile.svelte';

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

		<nav aria-label="Main">
			<ul class="flex text-[0.8125rem] text-muted-foreground sm:gap-1.5">
				<li class="max-sm:hidden">
					<a
						href="/#features"
						class="block rounded-sm px-2.5 py-2 transition-colors hover:text-foreground"
					>
						Features
					</a>
				</li>
				<li>
					<a
						href="/docs/"
						class="block rounded-sm px-2.5 py-2 transition-colors hover:text-foreground"
					>
						Docs
					</a>
				</li>
				<li class="max-[26rem]:hidden">
					<a
						href="/download/"
						class="block rounded-sm px-2.5 py-2 transition-colors hover:text-foreground"
					>
						Download
					</a>
				</li>
				<li>
					<a
						href={REPO_URL}
						class="flex items-center gap-1.5 rounded-sm py-2 pl-2.5 font-medium text-foreground"
					>
						<GithubIcon class="size-4" /><span class="max-[26rem]:sr-only">GitHub</span>
					</a>
				</li>
			</ul>
		</nav>
	</div>
</header>
