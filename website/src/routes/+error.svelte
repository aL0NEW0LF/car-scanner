<script lang="ts">
	import { page } from '$app/state';
	import SiteFrame from '#lib/components/site-frame.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { API_HREF } from '#lib/data/api.js';
	import { site } from '#lib/data/site.js';

	const message = $derived(
		page.status === 404 ? "This page doesn't exist." : 'Something went wrong.'
	);
	/** The API docs were at the root of the domain before there was a website. */
	const movedTo = $derived(
		/^\/obd-(core|android|simulator|signalsets)\//.test(page.url.pathname) ? API_HREF : null
	);
</script>

<svelte:head><title>{message} | {site.name}</title></svelte:head>

<SiteFrame>
	<section class="gutter py-32">
		<h1 class="display">{movedTo ? 'The API docs have moved.' : message}</h1>
		<div class="mt-10 flex flex-wrap gap-2.5">
			{#if movedTo}
				<Button href={movedTo} size="lg">Go to the API reference</Button>
			{/if}
			<Button href="/" variant={movedTo ? 'outline' : 'default'} size="lg">
				Go to the home page
			</Button>
			<Button href="/docs/" variant="outline" size="lg">Read the docs</Button>
		</div>
	</section>
</SiteFrame>
