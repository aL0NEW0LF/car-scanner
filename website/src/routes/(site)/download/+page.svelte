<script lang="ts">
	import AndroidIcon from '@lucide/svelte/icons/smartphone';
	import DesktopIcon from '@lucide/svelte/icons/monitor';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import Seo from '#lib/components/seo.svelte';
	import Tile from '#lib/components/tile.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { REPO_URL, site } from '#lib/data/site.js';

	const steps = [
		{
			title: 'Download the APK',
			text: 'On your phone, open the latest release and tap the file that ends in .apk.'
		},
		{
			title: 'Open it',
			text: 'Android asks you to allow installs from your browser or file manager. This is needed once.'
		},
		{
			title: 'Connect, or try a demo car',
			text: 'The demo cars are at the bottom of the Connect tab and work without an adapter.'
		}
	];
	const link =
		'border-b border-primary font-medium text-foreground transition-colors hover:border-foreground';
</script>

<Seo
	title="Download | {site.name}"
	description="Download Car Scanner for Android 12 or later. Free and open source, without an account."
	path="/download/"
/>

<section class="gutter pt-16 lg:pt-24">
	<h1 class="-ml-[0.04em] display">Download</h1>

	<div class="mt-12 grid gap-4 lg:grid-cols-[1.6fr_1fr]">
		<div class="rounded-2xl border border-edge bg-card p-6 sm:p-9">
			<Tile class="w-16 -rotate-6 bg-background text-azure"><AndroidIcon strokeWidth={1.5} /></Tile>
			<h2 class="mt-6 text-2xl font-semibold tracking-[-0.03em]">Android</h2>
			<p class="mt-2 max-w-md text-pretty text-muted-foreground">
				For Android 12 or later, with a Bluetooth or Wi-Fi adapter. In English, French and Arabic.
			</p>
			<Button href={site.downloadUrl} size="lg" class="mt-7">
				<DownloadIcon />Get the latest version
			</Button>
			<p class="mt-3.5 text-sm text-muted-foreground">
				An APK of about 4 MB, from GitHub Releases.
			</p>
		</div>

		<div class="rounded-2xl border p-6 sm:p-9">
			<Tile class="w-16 rotate-6 text-steel"><DesktopIcon strokeWidth={1.5} /></Tile>
			<h2 class="mt-6 text-2xl font-semibold tracking-[-0.03em]">Windows, macOS and Linux</h2>
			<p class="mt-2 text-pretty text-muted-foreground">
				In the making. There is nothing to download yet. You can
				<a href="{REPO_URL}/tree/main/apps/desktop" class={link}>follow the work on GitHub</a>.
			</p>
		</div>
	</div>
</section>

<section aria-labelledby="install" class="gutter pt-24">
	<h2 id="install" class="-ml-[0.04em] subdisplay">Install it</h2>
	<ol class="mt-10 grid gap-x-8 gap-y-9 md:grid-cols-3">
		{#each steps as { title, text }, i (title)}
			<li>
				<span class="text-sm text-faint tabular-nums">{i + 1}</span>
				<h3 class="mt-1.5 font-semibold tracking-[-0.015em]">{title}</h3>
				<p class="mt-1 text-sm text-pretty text-muted-foreground">{text}</p>
			</li>
		{/each}
	</ol>
	<p class="mt-10 text-muted-foreground">
		The <a href="/docs/install/" class={link}>guide</a> goes on from there, with each kind of adapter.
	</p>
</section>

<section aria-labelledby="verify" class="gutter pt-24">
	<h2 id="verify" class="-ml-[0.04em] subdisplay">Check that it's ours</h2>
	<div class="mt-8 max-w-168 space-y-4 text-muted-foreground">
		<p>
			Every release is signed with the same key, so Android refuses an update from anyone else. For
			the first install, you can compare the certificate with
			<code class="font-mono text-sm text-foreground">apksigner verify --print-certs</code>. Its
			SHA-256 is:
		</p>
		<p class="rounded-lg border bg-popover px-4 py-3 font-mono text-sm break-all text-foreground">
			900d244805b561bba4bf3e2de2bfd2bfe0cb551007c17ced3aedb1b6553b0a3a
		</p>
		<p>Each release also comes with the checksum of its APK.</p>
	</div>
</section>
