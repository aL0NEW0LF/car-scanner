<script lang="ts">
	import Markdown from '#lib/components/markdown/markdown.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { site } from '#lib/data/site.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<Seo
	title="Privacy | {site.name}"
	description="What Car Scanner reads stays on your phone, unless you send it somewhere yourself."
	path="/privacy/"
/>

<section class="gutter pt-16 lg:pt-24">
	<h1 class="-ml-[0.04em] display">Privacy</h1>
	<div class="mt-10 max-w-168 text-muted-foreground"><Markdown blocks={data.blocks} /></div>
</section>
