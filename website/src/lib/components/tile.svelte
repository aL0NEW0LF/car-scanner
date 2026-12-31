<script lang="ts">
	import type { HTMLAttributes } from 'svelte/elements';
	import { cn } from '#lib/utils.js';

	let { class: className, children, ...rest }: HTMLAttributes<HTMLSpanElement> = $props();
</script>

<!--
	The rounded square every mark sits on. Set its width; the corners and the mark scale with it. A width
	class on the mark overrides the default share.
-->
<span
	class={cn(
		'grid aspect-square shrink-0 place-items-center rounded-[25%] border border-edge bg-card [:where(&>svg)]:h-auto [:where(&>svg)]:w-[56%]',
		className
	)}
	{...rest}
>
	{@render children?.()}
</span>
