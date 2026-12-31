<script lang="ts">
	import BluetoothIcon from '@lucide/svelte/icons/bluetooth';
	import PlugIcon from '@lucide/svelte/icons/plug';
	import WifiIcon from '@lucide/svelte/icons/wifi';
	import SectionTitle from '../section-title.svelte';
	import Tile from '../tile.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { REPO_URL } from '#lib/data/site.js';
</script>

<section aria-labelledby="adapters" class="gutter pt-32 lg:pt-44">
	<SectionTitle id="adapters" title="Made for the cheap ones." note="Quirks included." />

	<div class="mt-14 grid gap-x-16 gap-y-12 lg:grid-cols-[1fr_1.15fr] lg:items-center">
		<div class="flex justify-center max-lg:order-last lg:justify-start" aria-hidden="true">
			<Tile class="mt-8 w-28 -rotate-9 text-sky sm:w-36"><BluetoothIcon strokeWidth={1.5} /></Tile>
			<Tile class="z-10 -ml-3 w-32 rotate-4 text-bone sm:w-44"><PlugIcon strokeWidth={1.5} /></Tile>
			<Tile class="mt-12 -ml-3 w-24 rotate-12 text-azure sm:w-32">
				<WifiIcon strokeWidth={1.5} />
			</Tile>
		</div>
		<div class="max-w-xl space-y-4 text-lg text-pretty text-muted-foreground">
			<p>
				ELM327 clones drop replies, refuse commands and claim versions they don't have. The app
				expects that, asks yours what it can really do, and tells you when something is missing.
			</p>
			<p>
				It is early days: most testing so far was with simulated cars.
				<strong class="font-semibold text-foreground">
					Yours can be one of the first real ones.
				</strong>
			</p>
			<div class="flex flex-wrap gap-2.5 pt-3">
				<Button href="/docs/adapters/" variant="outline">Which adapters work</Button>
				<Button href="{REPO_URL}/issues/new?template=adapter_report.yml" variant="ghost">
					Report your result
				</Button>
			</div>
		</div>
	</div>
</section>
