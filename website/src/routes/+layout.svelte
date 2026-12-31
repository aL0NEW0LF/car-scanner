<script lang="ts">
	import '../app.css';
	import { onMount } from 'svelte';
	import inter from '#lib/assets/fonts/inter-latin-wght-normal.woff2';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	// Not in the CSS: a reload or a direct link to a section would then scroll there from the top.
	onMount(() => document.documentElement.classList.add('motion-safe:scroll-smooth'));
</script>

<svelte:head>
	<!-- Fetched together with the CSS, so that the headings don't start out in another font. -->
	<link rel="preload" href={inter} as="font" type="font/woff2" crossorigin="anonymous" />
</svelte:head>

{@render children()}
