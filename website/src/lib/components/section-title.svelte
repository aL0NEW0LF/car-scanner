<script lang="ts">
	let { id, title, note }: { id: string; title: string; note?: string } = $props();
</script>

<!-- The title is what you scan for, in white; the note is the second voice, set back and in grey. -->
<h2 {id} class="-ml-[0.04em] display">
	<span class="block">{title}</span>
	{#if note}
		<span class="ml-[0.55em] block text-faint md:ml-[0.9em]">{note}</span>
	{/if}
</h2>
