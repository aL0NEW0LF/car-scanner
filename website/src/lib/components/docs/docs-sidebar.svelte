<script lang="ts">
	import ChevronIcon from '@lucide/svelte/icons/chevron-right';
	import { afterNavigate } from '$app/navigation';
	import { page } from '$app/state';
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import * as Sidebar from '#lib/components/ui/sidebar/index.js';
	import { API_HREF, type ApiModule } from '#lib/data/api.js';
	import { docGroups, docHref } from '#lib/data/docs.js';

	let { modules }: { modules: ApiModule[] } = $props();

	const sidebar = Sidebar.useSidebar();
	let content = $state<HTMLElement | null>(null);

	afterNavigate(() => {
		sidebar.setOpenMobile(false);
		// Long lists: keep the page that is being read in sight.
		const link = content?.querySelector<HTMLElement>('[aria-current=page]');
		if (!content || !link) return;
		const { top, bottom } = link.getBoundingClientRect();
		const frame = content.getBoundingClientRect();
		if (top < frame.top || bottom > frame.bottom) {
			content.scrollTop += top - frame.top - frame.height / 3;
		}
	});

	const isCurrent = (href: string) => page.url.pathname === href;
	const isInside = (href: string) => page.url.pathname.startsWith(href);
</script>

{#snippet link(href: string, title: string)}
	<Sidebar.MenuItem>
		<Sidebar.MenuButton isActive={isCurrent(href)} class="text-muted-foreground">
			{#snippet child({ props })}
				<a {href} aria-current={isCurrent(href) ? 'page' : undefined} {...props}>
					<span>{title}</span>
				</a>
			{/snippet}
		</Sidebar.MenuButton>
	</Sidebar.MenuItem>
{/snippet}

<!-- On phones a drawer, elsewhere a column that stays while the page scrolls. -->
<Sidebar.Root
	collapsible={sidebar.isMobile ? 'offcanvas' : 'none'}
	class={sidebar.isMobile ? '' : 'sticky top-16 h-[calc(100dvh-4rem)] shrink-0 max-md:hidden'}
>
	<Sidebar.Content
		bind:ref={content}
		class="[scrollbar-width:thin] [scrollbar-color:var(--muted)_transparent] pt-2 pb-10"
	>
		<nav aria-label="Documentation">
			<Sidebar.Group class="pb-0">
				<Sidebar.Menu>{@render link('/docs/', 'Overview')}</Sidebar.Menu>
			</Sidebar.Group>

			{#each docGroups as { title, pages } (title)}
				<Sidebar.Group class="pb-0">
					<Sidebar.GroupLabel class="text-sm font-semibold text-foreground">
						{title}
					</Sidebar.GroupLabel>
					<Sidebar.GroupContent>
						<Sidebar.Menu>
							{#each pages as { slug, title } (slug)}
								{@render link(docHref(slug), title)}
							{/each}
						</Sidebar.Menu>
					</Sidebar.GroupContent>
				</Sidebar.Group>

				{#if title === 'Kotlin library'}
					<Sidebar.Group class="pb-0">
						<Sidebar.GroupLabel class="text-sm font-semibold text-foreground">
							Kotlin API reference
						</Sidebar.GroupLabel>
						<Sidebar.GroupContent>
							<Sidebar.Menu>
								{@render link(API_HREF, 'All modules')}
								{#each modules as { name, href, types } (name)}
									<!-- The module that is being read is open; the others open on demand. -->
									{#key isInside(href)}
										<Collapsible.Root open={isInside(href)} class="group/module">
											<Sidebar.MenuItem>
												<Collapsible.Trigger>
													{#snippet child({ props })}
														<Sidebar.MenuButton class="text-muted-foreground" {...props}>
															<span>{name}</span>
															<ChevronIcon
																class="ml-auto transition-transform group-data-open/module:rotate-90"
															/>
														</Sidebar.MenuButton>
													{/snippet}
												</Collapsible.Trigger>
												<Collapsible.Content>
													<Sidebar.MenuSub class="mr-0 pr-0">
														{#each [{ name: 'Overview', href }, ...types] as type (type.href)}
															<Sidebar.MenuSubItem>
																<Sidebar.MenuSubButton
																	href={type.href}
																	isActive={isCurrent(type.href)}
																	aria-current={isCurrent(type.href) ? 'page' : undefined}
																	class="text-muted-foreground"
																>
																	<span>{type.name}</span>
																</Sidebar.MenuSubButton>
															</Sidebar.MenuSubItem>
														{/each}
													</Sidebar.MenuSub>
												</Collapsible.Content>
											</Sidebar.MenuItem>
										</Collapsible.Root>
									{/key}
								{/each}
							</Sidebar.Menu>
						</Sidebar.GroupContent>
					</Sidebar.Group>
				{/if}
			{/each}
		</nav>
	</Sidebar.Content>
</Sidebar.Root>
