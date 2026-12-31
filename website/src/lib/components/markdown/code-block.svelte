<script lang="ts">
	import CheckIcon from '@lucide/svelte/icons/check';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import { Button } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';

	type Props = {
		text: string;
		/** `text`, highlighted when the site was built. */
		html: string;
		class?: string;
	};
	let { text, html, class: className }: Props = $props();

	let copied = $state(false);

	async function copy() {
		await navigator.clipboard.writeText(text);
		copied = true;
		setTimeout(() => (copied = false), 2000);
	}
</script>

<div class={cn('code group relative rounded-lg border bg-popover', className)}>
	<div class="overflow-x-auto px-4 py-3.5">
		<!-- eslint-disable-next-line svelte/no-at-html-tags -->
		{@html html}
	</div>
	<Button
		variant="ghost"
		size="icon-sm"
		class="absolute top-1.5 right-1.5 size-8 bg-popover opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
		aria-label={copied ? 'Copied' : 'Copy the code'}
		onclick={copy}
	>
		{#if copied}<CheckIcon />{:else}<CopyIcon />{/if}
	</Button>
</div>

<style>
	.code :global {
		pre {
			/* Over the background that the highlighter writes into the element. */
			background: none !important;
			width: max-content;
			font-size: 0.8125rem;
			line-height: 1.7;
		}
		pre a {
			text-decoration: underline;
			text-decoration-color: var(--faint);
			text-underline-offset: 0.25em;
		}
		pre a:hover {
			text-decoration-color: currentcolor;
		}
	}
</style>
