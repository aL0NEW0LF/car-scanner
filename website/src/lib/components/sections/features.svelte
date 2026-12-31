<script lang="ts">
	import CarDataIcon from '@lucide/svelte/icons/thermometer';
	import CheckIcon from '@lucide/svelte/icons/clipboard-check';
	import CodesIcon from '@lucide/svelte/icons/triangle-alert';
	import LiveIcon from '@lucide/svelte/icons/gauge';
	import ModulesIcon from '@lucide/svelte/icons/cpu';
	import TripsIcon from '@lucide/svelte/icons/route';
	import SectionTitle from '../section-title.svelte';
	import Tile from '../tile.svelte';

	const features = [
		{
			name: 'Live values',
			text: 'Gauges and charts of what the engine is doing right now.',
			Icon: LiveIcon,
			tile: 'w-30 -rotate-7 sm:mt-4'
		},
		{
			name: 'Fault codes',
			text: 'Stored, pending and permanent codes, with what they mean.',
			Icon: CodesIcon,
			tile: 'w-24 rotate-5 sm:mt-16'
		},
		{
			name: 'Modules',
			text: "Finds the car's computers and reads the fault codes of each.",
			Icon: ModulesIcon,
			tile: 'w-21 -rotate-11 sm:mt-2'
		},
		{
			name: 'Used-car check',
			text: 'Signs that codes were cleared just before a sale.',
			Icon: CheckIcon,
			tile: 'w-28 rotate-8 sm:mt-12'
		},
		{
			name: 'Car data',
			text: 'Oil temperature, gear and more, on cars that the OBDb knows.',
			Icon: CarDataIcon,
			tile: 'w-23 -rotate-4'
		},
		{
			name: 'Trips',
			text: 'Records a drive, charts it, and exports it as CSV.',
			Icon: TripsIcon,
			tile: 'w-29 rotate-10 sm:mt-10'
		}
	];
</script>

<section aria-labelledby="features" class="gutter pt-24 lg:pt-32">
	<SectionTitle id="features" title="It reads first." note="It asks before it writes." />

	<ul class="mt-14 grid grid-cols-2 gap-x-6 gap-y-10 sm:grid-cols-3 lg:grid-cols-6">
		{#each features as { name, text, Icon, tile } (name)}
			<li>
				<Tile class={tile}><Icon strokeWidth={1.5} /></Tile>
				<h3 class="mt-5 font-semibold tracking-[-0.015em]">{name}</h3>
				<p class="mt-1 text-sm text-pretty text-muted-foreground">{text}</p>
			</li>
		{/each}
	</ul>
</section>
