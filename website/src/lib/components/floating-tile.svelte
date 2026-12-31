<script lang="ts">
	import { Spring } from 'svelte/motion';
	import type { HTMLAttributes } from 'svelte/elements';
	import Tile from './tile.svelte';

	let { children, ...rest }: HTMLAttributes<HTMLDivElement> = $props();

	const HELD = { stiffness: 0.3, damping: 0.75 };
	const LET_GO = { stiffness: 0.045, damping: 0.2 };

	const offset = new Spring({ x: 0, y: 0 }, LET_GO);
	let held = $state(false);
	let grip = { x: 0, y: 0 };

	/** The tile leans into the direction it is pulled. */
	const lean = $derived(
		Math.max(-20, Math.min(20, (offset.target.x - offset.current.x) * (held ? 0.35 : 0.12)))
	);

	function pickUp(event: PointerEvent & { currentTarget: HTMLElement }) {
		// On touch screens a drag scrolls the page.
		if (event.pointerType === 'touch' || event.button !== 0) return;
		event.preventDefault();
		event.currentTarget.setPointerCapture(event.pointerId);
		grip = { x: event.clientX - offset.current.x, y: event.clientY - offset.current.y };
		held = true;
		Object.assign(offset, HELD);
	}

	function move(event: PointerEvent) {
		if (held) offset.target = { x: event.clientX - grip.x, y: event.clientY - grip.y };
	}

	function letGo() {
		held = false;
		Object.assign(offset, LET_GO);
		offset.target = { x: 0, y: 0 };
	}
</script>

<!-- Set --x, --y, --size and --rotate from outside. Purely decorative, so it is hidden from screen readers. -->
<div
	class={['floating', { held }]}
	style:translate="{offset.current.x}px {offset.current.y}px"
	style:--lean="{lean}deg"
	aria-hidden="true"
	onpointerdown={pickUp}
	onpointermove={move}
	onlostpointercapture={letGo}
	{...rest}
>
	<Tile class="tile w-full">{@render children?.()}</Tile>
</div>

<style>
	.floating {
		position: absolute;
		left: var(--x);
		top: var(--y);
		width: var(--size);
		cursor: grab;
		user-select: none;
	}
	.held {
		z-index: 10;
		cursor: grabbing;
	}
	.floating > :global(.tile) {
		rotate: calc(var(--rotate) + var(--lean));
		box-shadow: 0 12px 32px -16px #000;
	}
	@media (prefers-reduced-motion: no-preference) {
		.floating > :global(.tile) {
			animation: arrive 0.9s cubic-bezier(0.2, 0.7, 0.2, 1) both;
			animation-delay: var(--delay, 0s);
		}
	}
	@keyframes arrive {
		from {
			opacity: 0;
			translate: 0 32px;
			rotate: calc(var(--rotate) + 24deg);
			scale: 0.6;
		}
	}
</style>
