<script lang="ts">
	let { html }: { html: string } = $props();

	/** Puts a copy button on every code block. */
	function copyButtons(node: HTMLElement) {
		for (const block of node.querySelectorAll('pre')) {
			const button = document.createElement('button');
			button.type = 'button';
			button.className = 'copy';
			button.textContent = 'Copy';
			button.addEventListener('click', () => {
				void navigator.clipboard.writeText(block.querySelector('code')?.textContent ?? '').then(
					() => (button.textContent = 'Copied'),
					() => (button.textContent = 'Not copied')
				);
				setTimeout(() => (button.textContent = 'Copy'), 2000);
			});
			const frame = document.createElement('div');
			frame.className = 'code';
			block.replaceWith(frame);
			frame.append(block, button);
		}
	}
</script>

<!-- The HTML is made from this repository's own Markdown when the site is built. -->
{#key html}
	<!-- eslint-disable-next-line svelte/no-at-html-tags -->
	<div class="prose" {@attach copyButtons}>{@html html}</div>
{/key}

<style>
	.prose {
		color: var(--muted-foreground);
		line-height: 1.75;
		overflow-wrap: break-word;

		:global {
			> :first-child {
				margin-top: 0;
			}
			p,
			ul,
			ol,
			blockquote,
			.table,
			.code,
			pre {
				margin-block: 1rem;
			}
			h2,
			h3,
			h4 {
				color: var(--foreground);
				font-weight: 600;
				line-height: 1.3;
				text-wrap: balance;
			}
			h2 {
				margin: 3rem 0 1rem;
				font-size: 1.5rem;
				letter-spacing: -0.025em;
			}
			h3 {
				margin: 2rem 0 0.75rem;
				font-size: 1.0625rem;
				letter-spacing: -0.01em;
			}
			:is(h2, h3, h4) a:hover {
				text-decoration: underline;
				text-decoration-color: var(--faint);
				text-decoration-thickness: 1px;
				text-underline-offset: 0.2em;
			}
			strong {
				color: var(--foreground);
				font-weight: 600;
			}
			:is(p, li, td) a {
				border-bottom: 1px solid var(--primary);
				color: var(--foreground);
				font-weight: 500;
				transition: border-color 150ms;
			}
			:is(p, li, td) a:hover {
				border-color: var(--foreground);
			}
			ul {
				list-style: disc;
				padding-left: 1.625rem;
			}
			ol {
				list-style: decimal;
				padding-left: 1.625rem;
			}
			li {
				margin-block: 0.45rem;
				padding-left: 0.3rem;
			}
			li::marker {
				color: var(--faint);
			}
			blockquote {
				border: 1px solid var(--border);
				border-radius: var(--radius);
				background: var(--card);
				padding: 0.75rem 1rem;
			}
			blockquote p {
				margin-block: 0;
			}
			code {
				font-family: var(--font-mono);
				font-size: 0.84em;
			}
			:not(pre) > code {
				border-radius: 0.3rem;
				background: var(--muted);
				padding: 0.15em 0.38em;
				color: var(--foreground);
			}
			.code {
				position: relative;
			}
			.code pre {
				margin: 0;
			}
			pre {
				overflow-x: auto;
				border: 1px solid var(--border);
				border-radius: var(--radius);
				/* Over the background that the highlighter writes into the element. */
				background: var(--popover) !important;
				padding: 0.9rem 1rem;
				font-size: 0.9375rem;
				line-height: 1.65;
			}
			.copy {
				position: absolute;
				top: 0.5rem;
				right: 0.5rem;
				border: 1px solid var(--border);
				border-radius: 0.375rem;
				background: var(--popover);
				padding: 0.2rem 0.55rem;
				font-size: 0.75rem;
				line-height: 1.4;
				opacity: 0;
				transition: opacity 150ms;
			}
			.copy:hover {
				color: var(--foreground);
			}
			.code:hover .copy,
			.copy:focus-visible {
				opacity: 1;
			}
			@media (hover: none) {
				.copy {
					opacity: 1;
				}
			}
			.table {
				overflow-x: auto;
				border: 1px solid var(--border);
				border-radius: var(--radius);
			}
			table {
				width: 100%;
				border-collapse: collapse;
				font-size: 0.8125rem;
				line-height: 1.65;
			}
			th,
			td {
				padding: 0.7rem 0.8rem;
				text-align: left;
				vertical-align: top;
			}
			th {
				color: var(--foreground);
				font-weight: 600;
			}
			td {
				border-top: 1px solid var(--border);
			}
			td:first-child {
				min-width: 8rem;
			}
		}
	}
</style>
