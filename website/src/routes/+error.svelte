<script lang="ts">
	import { page } from '$app/state';
	import { Button } from '#lib/components/ui/button/index.js';
	import { site } from '#lib/data/site.js';

	const message = $derived(
		page.status === 404 ? "This page doesn't exist." : 'Something went wrong.'
	);
</script>

<svelte:head><title>{message} | {site.name}</title></svelte:head>

<section class="gutter py-32">
	<h1 class="display">{message}</h1>
	<Button href="/" size="lg" class="mt-10">Go to the home page</Button>
</section>
