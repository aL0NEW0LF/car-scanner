<script lang="ts">
	import CodeBlock from '../markdown/code-block.svelte';
	import SectionTitle from '../section-title.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { API_HREF } from '#lib/data/api.js';

	let { example }: { example: { text: string; html: string } } = $props();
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
				<Button href={API_HREF} variant="outline">API reference</Button>
			</div>
		</div>
		<CodeBlock {...example} class="min-w-0 rounded-2xl border-edge bg-card sm:p-3" />
	</div>
</section>
