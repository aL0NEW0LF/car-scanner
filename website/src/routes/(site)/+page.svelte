<script lang="ts">
	import Adapters from '#lib/components/sections/adapters.svelte';
	import Closing from '#lib/components/sections/closing.svelte';
	import Features from '#lib/components/sections/features.svelte';
	import Hero from '#lib/components/sections/hero.svelte';
	import Library from '#lib/components/sections/library.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { site } from '#lib/data/site.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<Seo title="{site.name} | {site.tagline}" description={site.description} path="/" />

<Hero />
<Features />
<Adapters />
<Library example={data.example} />
<Closing />
