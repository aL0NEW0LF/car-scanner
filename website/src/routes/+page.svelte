<script lang="ts">
	import Features from '#lib/components/sections/features.svelte';
	import Hero from '#lib/components/sections/hero.svelte';
	import { site, SITE_URL } from '#lib/data/site.js';

	const title = `${site.name} | ${site.tagline}`;
</script>

<svelte:head>
	<title>{title}</title>
	<meta name="description" content={site.description} />
	<link rel="canonical" href="{SITE_URL}/" />
	<meta property="og:type" content="website" />
	<meta property="og:site_name" content={site.name} />
	<meta property="og:url" content="{SITE_URL}/" />
	<meta property="og:title" content={title} />
	<meta property="og:description" content={site.description} />
</svelte:head>

<Hero />
<Features />
