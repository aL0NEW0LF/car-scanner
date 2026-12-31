<script lang="ts">
	import ExternalIcon from '@lucide/svelte/icons/arrow-up-right';
	import { page } from '$app/state';
	import { docGroups, docHref } from '#lib/data/docs.js';

	const link =
		'block rounded-md px-2.5 py-1.5 text-sm text-muted-foreground transition-colors hover:text-foreground aria-[current=page]:bg-muted aria-[current=page]:font-medium aria-[current=page]:text-foreground';
	const current = (href: string) => (page.url.pathname === href ? 'page' : undefined);
</script>

<nav aria-label="Documentation">
	<a href="/docs/" aria-current={current('/docs/')} class={link}>Overview</a>

	{#each docGroups as { title, pages, links } (title)}
		<p class="mt-6 mb-1.5 px-2.5 text-sm font-semibold">{title}</p>
		<ul class="ml-2.5 space-y-px border-l pl-1.5">
			{#each pages as { slug, title } (slug)}
				<li>
					<a href={docHref(slug)} aria-current={current(docHref(slug))} class={link}>{title}</a>
				</li>
			{/each}
			{#each links ?? [] as { title, href } (href)}
				<li>
					<a {href} rel="external" class={[link, 'flex items-center gap-1']}>
						{title}<ExternalIcon class="size-3.5" aria-hidden="true" />
					</a>
				</li>
			{/each}
		</ul>
	{/each}
</nav>
