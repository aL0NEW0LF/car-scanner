<script lang="ts">
	let { id, title }: { id: string; title: string } = $props();
</script>

<h2 {id} class="mt-12 mb-4 text-2xl font-semibold tracking-[-0.025em] text-foreground">
	<a href="#{id}" class="decoration-faint underline-offset-4 hover:underline">{title}</a>
</h2>
