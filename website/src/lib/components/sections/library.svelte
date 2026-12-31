<script lang="ts">
	import SectionTitle from '../section-title.svelte';
	import { Button } from '#lib/components/ui/button/index.js';

	let { code }: { code: string } = $props();
</script>

<section aria-labelledby="library" class="gutter pt-32 lg:pt-44">
	<SectionTitle id="library" title="Build your own." note="The library is open too." />

	<div class="mt-14 grid gap-x-16 gap-y-10 lg:grid-cols-[1fr_1.35fr] lg:items-center">
		<div>
			<p class="max-w-md text-lg text-pretty text-muted-foreground">
				The OBD library under the app is a Kotlin project of its own: Bluetooth and Wi-Fi adapters,
				live values, fault codes, other modules, and a simulated car to test against.
			</p>
			<div class="mt-7 flex flex-wrap gap-2.5">
				<Button href="/docs/kotlin/">Read the library docs</Button>
				<Button href="/kotlin/api/" rel="external" variant="outline">API reference</Button>
			</div>
		</div>
		<div
			class="code min-w-0 rounded-2xl border border-edge bg-card p-5 text-sm leading-[1.7] sm:p-7"
		>
			<!-- Highlighted from our own code when the site is built. -->
			<!-- eslint-disable-next-line svelte/no-at-html-tags -->
			{@html code}
		</div>
	</div>
</section>

<style>
	.code :global(pre) {
		overflow-x: auto;
		/* Over the background that the highlighter writes into the element. */
		background: none !important;
		font-family: var(--font-mono);
	}
</style>
