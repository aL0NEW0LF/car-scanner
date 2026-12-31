import tailwindcss from '@tailwindcss/vite';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	// The library docs are made from the libraries' READMEs, outside this folder.
	server: { fs: { allow: ['.', '../libs'] } },
	plugins: [
		tailwindcss(),
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// Plain files in build/: GitHub Pages serves them, next to the Maven repository and the API docs.
			adapter: adapter({ fallback: '404.html' })
		})
	]
});
