<script lang="ts">
	import DocsPage from '#lib/components/docs/docs-page.svelte';
	import LinkList from '#lib/components/docs/link-list.svelte';
	import Seo from '#lib/components/seo.svelte';
	import { API_HREF } from '#lib/data/api.js';
	import { docHref } from '#lib/data/docs.js';
	import { site } from '#lib/data/site.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
</script>

<Seo
	title="Kotlin API reference | {site.name}"
	description="Every public type and function of the Kotlin OBD library for ELM327 adapters."
	path={API_HREF}
/>

<DocsPage
	title="API reference"
	path={[{ title: 'Kotlin library', href: docHref('kotlin') }]}
	toc={[]}
	source="libs/obd-kotlin"
>
	<p class="leading-7">
		Every public type and function of the library, from the comments in its source code. New here?
		Start with the <a href={docHref('kotlin/quick-start')} class="text-link">quick start</a>.
	</p>
	<LinkList links={data.modules} code />
</DocsPage>
