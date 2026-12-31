<script lang="ts">
	import ActivityIcon from '@lucide/svelte/icons/activity';
	import BatteryIcon from '@lucide/svelte/icons/battery-full';
	import BluetoothIcon from '@lucide/svelte/icons/bluetooth';
	import CheckIcon from '@lucide/svelte/icons/clipboard-check';
	import RouteIcon from '@lucide/svelte/icons/route';
	import WarningIcon from '@lucide/svelte/icons/triangle-alert';
	import WifiIcon from '@lucide/svelte/icons/wifi';
	import { untrack } from 'svelte';
	import type { HTMLAttributes } from 'svelte/elements';
	import { whileVisible } from '#lib/attachments.js';
	import { Engine } from '#lib/engine.svelte.js';
	import { cn } from '#lib/utils.js';
	import Gauge from './gauge.svelte';

	let { class: className, ...rest }: HTMLAttributes<HTMLDivElement> = $props();

	const engine = new Engine();
	const load = $derived(engine.throttle ? 86 : 22);

	const tabs = [
		{ label: 'Live', Icon: ActivityIcon },
		{ label: 'Codes', Icon: WarningIcon },
		{ label: 'Check', Icon: CheckIcon },
		{ label: 'Trips', Icon: RouteIcon }
	];

	/** The last readings, for the chart: at first an engine that has been idling. */
	let readings = $state.raw(Array.from({ length: 56 }, (_, i) => 820 + 40 * Math.sin(i * 1.7)));
	$effect(() => {
		const reading = engine.rpm;
		untrack(() => (readings = [...readings.slice(1), reading]));
	});
	const line = $derived(
		readings.map((value, i) => `${(i / (readings.length - 1)) * 100},${40 - value / 175}`).join(' ')
	);

	/** Revs once when the phone is first seen, like a driver starting the car. */
	let started = false;
	function start() {
		if (!started) {
			started = true;
			setTimeout(() => (engine.throttle = true), 1000);
			setTimeout(() => (engine.throttle = false), 1900);
		}
		return engine.start();
	}
</script>

<!-- An illustration of the app, not a screenshot. Every size is a share of the phone's width. -->
<div class={cn('phone', className)} aria-hidden="true" {@attach whileVisible(start)} {...rest}>
	<div class="body">
		<div class="screen">
			<div class="status">
				<span>21:47</span>
				<span class="camera"></span>
				<span class="icons"><BluetoothIcon /><WifiIcon /><BatteryIcon /></span>
			</div>

			<div class="bar">
				<span>Car Scanner</span>
				<span class="connected">Connected</span>
			</div>

			<Gauge rpm={engine.rpm} class="gauge" />

			<div class="values">
				<div><span>Coolant</span><b>89<small>°C</small></b></div>
				<div><span>Battery</span><b>14.1<small>V</small></b></div>
				<div><span>Engine load</span><b>{load}<small>%</small></b></div>
				<div><span>Speed</span><b>0<small>km/h</small></b></div>
			</div>

			<div class="chart">
				<span>Engine speed</span>
				<svg viewBox="0 0 100 40" preserveAspectRatio="none" fill="none">
					<polyline points={line} vector-effect="non-scaling-stroke" />
				</svg>
			</div>

			<div class="tabs">
				{#each tabs as { label, Icon }, i (label)}
					<span class={{ active: i === 0 }}><i><Icon /></i>{label}</span>
				{/each}
			</div>
		</div>
	</div>
</div>

<style>
	.phone {
		container-type: inline-size;
	}
	.body {
		border-radius: 13cqw;
		background: #000;
		padding: 2.6cqw;
		box-shadow:
			inset 0 0 0 0.8cqw #46464b,
			inset 0 0 0 1.4cqw #161617,
			0 24px 60px -12px rgb(0 0 0 / 0.9);
	}
	.screen {
		display: flex;
		flex-direction: column;
		aspect-ratio: 9 / 19.6;
		overflow: hidden;
		border-radius: 10.6cqw;
		background: #0b0b0c;
		padding: 0 4.5cqw;
		font-size: 3.6cqw;
		line-height: 1.2;
	}

	.status {
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		padding: 3.4cqw 2.5cqw 0;
		font-weight: 600;
	}
	.camera {
		width: 4.6cqw;
		aspect-ratio: 1;
		border-radius: 50%;
		background: #000;
		box-shadow: 0 0 0 0.3cqw #1d1d1f;
	}
	.icons {
		display: flex;
		justify-content: end;
		gap: 1.4cqw;
	}
	.icons :global(svg) {
		width: 4.2cqw;
		height: 4.2cqw;
	}

	.bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-top: 6cqw;
		font-size: 6.4cqw;
		font-weight: 600;
		letter-spacing: -0.03em;
	}
	.connected {
		display: flex;
		align-items: center;
		gap: 1.6cqw;
		border-radius: 99px;
		background: #1d1d1f;
		padding: 1.5cqw 3cqw;
		font-size: 3.3cqw;
		font-weight: 500;
		letter-spacing: 0;
	}
	.connected::before {
		content: '';
		width: 1.8cqw;
		aspect-ratio: 1;
		border-radius: 50%;
		background: var(--success);
	}

	.phone :global(.gauge) {
		margin: 4.5cqw auto 0;
		width: 82%;
	}

	.values {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 2.2cqw;
		margin-top: 4cqw;
	}
	.values div,
	.chart {
		border-radius: 4cqw;
		background: #161618;
		padding: 2.6cqw 3.4cqw;
	}
	.values span,
	.chart span {
		display: block;
		color: var(--muted-foreground);
		font-size: 3.2cqw;
	}
	.values b {
		font-size: 6cqw;
		font-weight: 600;
		letter-spacing: -0.03em;
		font-variant-numeric: tabular-nums;
	}
	.values small {
		margin-left: 0.8cqw;
		color: var(--muted-foreground);
		font-size: 3.2cqw;
		font-weight: 400;
		letter-spacing: 0;
	}

	.chart {
		display: flex;
		flex: 1;
		flex-direction: column;
		margin-block: 2.2cqw 4.5cqw;
	}
	.chart svg {
		flex: 1;
		margin-top: 1.5cqw;
		width: 100%;
		min-height: 0;
	}
	.chart polyline {
		stroke: var(--primary);
		stroke-width: 1.6;
		stroke-linejoin: round;
	}

	.tabs {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
		padding-bottom: 5cqw;
		color: var(--muted-foreground);
		font-size: 3cqw;
		text-align: center;
	}
	.tabs i {
		display: grid;
		place-items: center;
		margin: 0 auto 0.8cqw;
		width: 13cqw;
		height: 6.6cqw;
		border-radius: 99px;
	}
	.tabs :global(svg) {
		width: 4.4cqw;
		height: 4.4cqw;
	}
	.active {
		color: var(--foreground);
		font-weight: 600;
	}
	.active i {
		background: var(--primary);
	}
</style>
