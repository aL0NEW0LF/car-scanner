<script lang="ts">
	// Only for the types of the snippets.
</script>

{#snippet box(title: string, note: string)}
	<div class="rounded-lg border border-edge bg-card px-3.5 py-2.5">
		<p class="text-sm font-semibold text-foreground">{title}</p>
		<p class="text-xs text-muted-foreground">{note}</p>
	</div>
{/snippet}

{#snippet link(label: string)}
	<div class="link flex shrink-0 items-center justify-center text-xs text-muted-foreground">
		<span class="bg-background px-1.5 py-1">{label}</span>
	</div>
{/snippet}

<!-- How the app reaches the car. Side by side if there is room, or else one below the other. -->
<div class="@container my-9">
	<figure class="flex flex-col @xl:flex-row @xl:items-center">
		<div class="flex-1 rounded-2xl border bg-popover p-3">
			<p class="mb-2.5 text-xs text-muted-foreground">Your phone</p>
			<div class="grid gap-2">
				{@render box('Car Scanner', 'What you see and tap')}
				{@render box('OBD library', 'Requests, replies, write guard')}
			</div>
		</div>
		{@render link('Bluetooth, Wi-Fi')}
		<div class="@xl:w-32">{@render box('Adapter', 'ELM327 or compatible')}</div>
		{@render link('OBD port')}
		<div class="flex-1 rounded-2xl border bg-popover p-3">
			<p class="mb-2.5 text-xs text-muted-foreground">Your car</p>
			<div class="grid gap-2">
				{@render box('Engine, gearbox', 'Standard addresses')}
				{@render box('ABS, airbag…', "The maker's own addresses")}
			</div>
		</div>
	</figure>
</div>

<style>
	/* The line runs behind its label. */
	.link {
		background: linear-gradient(var(--edge), var(--edge)) center / 1px 100% no-repeat;
		height: 4rem;
	}
	@container (width >= 36rem) {
		.link {
			flex-direction: column;
			background-size: 100% 1px;
			width: 4.75rem;
			text-align: center;
		}
		.link span {
			max-width: 4.25rem;
			line-height: 1.3;
		}
	}
</style>
