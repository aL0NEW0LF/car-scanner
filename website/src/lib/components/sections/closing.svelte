<script lang="ts">
	import DownloadIcon from '@lucide/svelte/icons/download';
	import { Button } from '#lib/components/ui/button/index.js';
</script>

<section aria-labelledby="privacy" class="gutter pt-32 lg:pt-44">
	<h2 id="privacy" class="-ml-[0.04em] max-w-5xl display">
		What your car says stays on your phone.
	</h2>
	<p class="mt-8 max-w-xl text-lg text-pretty text-muted-foreground">
		No account, no ads, no analytics. The app only goes online when you download the definitions of
		your car, and nothing it reads leaves the phone unless you send it.
	</p>
	<div class="mt-9 flex flex-wrap gap-2.5">
		<Button href="/download/" size="lg"><DownloadIcon />Download for Android</Button>
		<Button href="/privacy/" variant="outline" size="lg">Privacy in detail</Button>
	</div>
</section>
