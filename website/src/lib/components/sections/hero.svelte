<script lang="ts">
	import BatteryIcon from '@lucide/svelte/icons/battery-charging';
	import BluetoothIcon from '@lucide/svelte/icons/bluetooth';
	import CodesIcon from '@lucide/svelte/icons/triangle-alert';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import GaugeIcon from '@lucide/svelte/icons/gauge';
	import PlugIcon from '@lucide/svelte/icons/plug';
	import RouteIcon from '@lucide/svelte/icons/route';
	import CarScannerPhone from '../car-scanner-phone.svelte';
	import FloatingTile from '../floating-tile.svelte';
	import GithubIcon from '../icons/github.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { REPO_URL, site } from '#lib/data/site.js';

	const tiles = [
		{ name: 'gauge', Icon: GaugeIcon, colour: 'text-azure' },
		{ name: 'bluetooth', Icon: BluetoothIcon, colour: 'text-sky' },
		{ name: 'codes', Icon: CodesIcon, colour: 'text-amber' },
		{ name: 'plug', Icon: PlugIcon, colour: 'text-bone' },
		{ name: 'battery', Icon: BatteryIcon, colour: 'text-leaf' },
		{ name: 'route', Icon: RouteIcon, colour: 'text-coral' }
	];
</script>

<section class="hero gutter">
	<div class="copy">
		<h1 class="font-semibold tracking-[-0.045em]">
			<span class="block whitespace-nowrap">Know what</span>
			<span class="block whitespace-nowrap">your car knows.</span>
		</h1>
		<p class="intro text-lg text-pretty text-muted-foreground">
			Plug a cheap ELM327 adapter into your car and read it from your phone.
			<strong class="font-semibold text-foreground">Free, open source, no account.</strong>
		</p>

		<div class="actions">
			<Button href={site.downloadUrl} size="lg"><DownloadIcon />Download for Android</Button>
			<Button href={REPO_URL} variant="outline" size="lg"><GithubIcon />Source code</Button>
		</div>
		<p class="mt-4 text-sm text-muted-foreground">
			Android 12 or later. Try it with the demo car, no adapter needed.
		</p>
	</div>

	<CarScannerPhone class="phone" />
	<div class="tiles">
		{#each tiles as { name, Icon, colour }, i (name)}
			<FloatingTile data-tile={name} style="--delay: {0.15 + i * 0.07}s">
				<Icon class={colour} strokeWidth={1.5} />
			</FloatingTile>
		{/each}
	</div>
</section>

<style>
	h1 {
		margin-left: -0.05em;
		font-size: clamp(2rem, 11.6vw, 5.75rem);
		line-height: 1;
	}
	.intro {
		margin-block: 1.375rem 1.625rem;
	}
	.actions {
		display: grid;
		gap: 0.625rem;
	}
	.hero > :global(.phone) {
		rotate: 6deg;
	}

	/* Phones: a strip of tiles above the headline, the phone below everything. */
	@media (width < 64rem) {
		.hero {
			display: grid;
			grid-template-columns: minmax(0, 1fr);
			padding-top: 0.5rem;
		}
		.tiles {
			position: relative;
			grid-area: 1 / 1;
			container-type: inline-size;
			margin-bottom: 1.5rem;
		}
		.tiles::before {
			content: '';
			display: block;
			height: 38cqw;
		}
		.hero > :global(.phone) {
			margin: 4rem auto 0;
			width: min(68vw, 18rem);
		}
		.tiles > :global([data-tile='gauge']) {
			--x: -3cqw;
			--y: 4cqw;
			--size: 31cqw;
			--rotate: -13deg;
		}
		.tiles > :global([data-tile='codes']) {
			--x: 26cqw;
			--y: 13cqw;
			--size: 25cqw;
			--rotate: 8deg;
		}
		.tiles > :global([data-tile='battery']) {
			--x: 47cqw;
			--y: 0cqw;
			--size: 14cqw;
			--rotate: 15deg;
		}
		.tiles > :global([data-tile='plug']) {
			--x: 55cqw;
			--y: 23cqw;
			--size: 13cqw;
			--rotate: -10deg;
		}
		.tiles > :global([data-tile='route']) {
			--x: 63cqw;
			--y: 5cqw;
			--size: 14cqw;
			--rotate: -5deg;
		}
		.tiles > :global([data-tile='bluetooth']) {
			--x: 76cqw;
			--y: 13cqw;
			--size: 24cqw;
			--rotate: 12deg;
		}
	}

	/* Tablets: the strip and the headline on the left, the phone next to both. */
	@media (40rem <= width < 64rem) {
		.hero {
			grid-template-columns: minmax(0, 1fr) auto;
			column-gap: 3rem;
			padding-top: 1.5rem;
		}
		h1 {
			font-size: 7vw;
		}
		.hero > :global(.phone) {
			grid-area: 1 / 2 / span 2;
			align-self: center;
			margin: 0;
			width: 30vw;
		}
	}

	/* Wide screens: the tiles float around the phone. --u is 1px on a 1440px screen. */
	@media (width >= 64rem) {
		.hero {
			position: relative;
			height: var(--hero-height);
		}
		.copy {
			position: relative;
			z-index: 1;
			width: calc(var(--u) * 660);
			padding-top: calc(var(--u) * 132);
		}
		h1 {
			font-size: calc(var(--u) * 92);
		}
		.intro {
			margin-block: 1.75rem;
			max-width: max(calc(var(--u) * 450), 20rem);
		}
		.actions {
			grid-template-columns: repeat(2, auto);
			width: max-content;
		}
		.hero > :global(.phone),
		.tiles > :global([data-tile]) {
			position: absolute;
			z-index: 3;
		}
		.hero > :global(.phone) {
			z-index: 2;
			left: calc(50% + var(--u) * 236);
			top: calc(var(--u) * 40);
			width: calc(var(--u) * 318);
		}
		.tiles > :global([data-tile]) {
			left: calc(50% + var(--u) * var(--x));
			top: calc(var(--u) * var(--y));
			width: calc(var(--u) * var(--size));
		}
		.tiles > :global([data-tile='gauge']) {
			--x: 92;
			--y: 24;
			--size: 150;
			--rotate: -12deg;
		}
		.tiles > :global([data-tile='codes']) {
			--x: 548;
			--y: 150;
			--size: 116;
			--rotate: 11deg;
		}
		.tiles > :global([data-tile='battery']) {
			--x: 588;
			--y: 38;
			--size: 74;
			--rotate: 15deg;
		}
		.tiles > :global([data-tile='plug']) {
			--x: 166;
			--y: 470;
			--size: 78;
			--rotate: -9deg;
		}
		.tiles > :global([data-tile='route']) {
			--x: 84;
			--y: 566;
			--size: 132;
			--rotate: 9deg;
		}
		.tiles > :global([data-tile='bluetooth']) {
			--x: 504;
			--y: 600;
			--size: 126;
			--rotate: -10deg;
		}
	}
</style>
