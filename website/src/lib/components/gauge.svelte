<script lang="ts">
	import type { SVGAttributes } from 'svelte/elements';

	let { rpm, ...rest }: SVGAttributes<SVGSVGElement> & { rpm: number } = $props();

	const MAX = 8000;
	const RED_LINE = 6500;
	/** Degrees between zero and the maximum, centred on twelve o'clock. */
	const SWEEP = 240;
	const ARC = 'M27.25 142A84 84 0 1 1 172.75 142';

	const angle = (value: number) => (value / MAX) * SWEEP - SWEEP / 2;
	const share = (value: number) => (value / MAX) * 100;

	/** Point at `radius` from the centre of the dial, in the direction of `value`. */
	function point(value: number, radius: number) {
		const radians = (angle(value) * Math.PI) / 180;
		return { x: 100 + radius * Math.sin(radians), y: 100 - radius * Math.cos(radians) };
	}

	/** One mark and number per thousand. */
	const marks = Array.from({ length: MAX / 1000 + 1 }, (_, thousand) => ({
		thousand,
		outer: point(thousand * 1000, 76),
		inner: point(thousand * 1000, 70),
		label: point(thousand * 1000, 59)
	}));
</script>

<svg viewBox="8 8 184 164" fill="none" {...rest}>
	<path d={ARC} stroke-width="8" stroke-linecap="round" class="stroke-secondary" />
	<path
		d={ARC}
		pathLength="100"
		stroke-width="8"
		stroke-dasharray="{100 - share(RED_LINE)} 100"
		stroke-dashoffset={-share(RED_LINE)}
		class="stroke-coral/70"
	/>
	<path
		d={ARC}
		pathLength="100"
		stroke-width="8"
		stroke-linecap="round"
		stroke-dasharray="{share(rpm)} 100"
		class="stroke-primary transition-[stroke-dasharray] duration-150 ease-linear"
	/>

	{#each marks as { thousand, outer, inner, label } (thousand)}
		<path
			d="M{outer.x} {outer.y}L{inner.x} {inner.y}"
			stroke-width="1.6"
			class="stroke-muted-foreground"
		/>
		<text
			x={label.x}
			y={label.y + 4}
			text-anchor="middle"
			font-size="11"
			class="fill-muted-foreground font-medium"
		>
			{thousand}
		</text>
	{/each}

	<g
		style:rotate="{angle(rpm)}deg"
		class="origin-[100px_100px] transition-[rotate] duration-150 ease-linear"
	>
		<path d="M98.2 108L99.2 40h1.6L101.8 108z" class="fill-foreground" />
	</g>
	<circle cx="100" cy="100" r="7" class="fill-foreground" />
	<circle cx="100" cy="100" r="2.6" class="fill-card" />

	<text
		x="100"
		y="150"
		text-anchor="middle"
		font-size="27"
		letter-spacing="-1"
		class="fill-foreground font-semibold tabular-nums"
	>
		{rpm.toLocaleString('en', { maximumFractionDigits: 0 })}
	</text>
	<text x="100" y="165" text-anchor="middle" font-size="11" class="fill-muted-foreground">rpm</text>
</svg>
