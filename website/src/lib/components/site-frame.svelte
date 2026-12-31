<script lang="ts">
	import type { Snippet } from 'svelte';
	import SiteFooter from './site-footer.svelte';
	import SiteHeader from './site-header.svelte';

	let { children }: { children: Snippet } = $props();
</script>

<!-- Clips the tiles of the home page, which can stand partly past the right edge. -->
<div class="flex min-h-dvh flex-col overflow-x-clip">
	<SiteHeader />
	<main class="flex-1">{@render children()}</main>
	<SiteFooter />
</div>
