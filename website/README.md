# Car Scanner website

The site for the Car Scanner apps and libraries, for <https://obd.fakhreeddine.dev>. Built with SvelteKit, Svelte 5,
Tailwind CSS 4 and shadcn-svelte, as static files.

## Development

Requires Node 24 or later and pnpm. Run these in `website/`:

```sh
pnpm install
pnpm dev        # start the dev server
pnpm check      # type-check
pnpm lint       # prettier + eslint
pnpm format     # format all files
pnpm build      # the static site, in build/
pnpm preview    # serve what was built
```

To add a shadcn-svelte component: `pnpm dlx shadcn-svelte@latest add <component>`.

`@lucide/svelte` stays on 1.96 for now: 1.97.0 was published with its files in the wrong folders, so its icons can't be
imported.

## Structure

```
src/
  app.css                 Tailwind theme, colours and font
  lib/
    data/site.ts          Name, description and links of the site
    components/
      sections/           One component per section of the home page
      ui/                 shadcn-svelte components
      *.svelte            Shared pieces (header, footer, tiles, phone, gauge)
    engine.svelte.ts      The simulated engine behind the phone
  routes/                 The pages
```

- The site is dark only: a black page, near-black tiles, and one blue for what you can act on.
- The phone on the home page is a drawing of the app, not a screenshot.
- No analytics, cookies or requests to other sites: the project promises privacy, and so does its website.
- `/maven` (the Kotlin library's Maven repository) and `/kotlin/api` (its API docs) belong to the same domain but aren't
  part of this project. Don't add routes with those names, and give links to them `rel="external"`.

## Credits

The style is inspired by [T3 Code](https://github.com/pingdotgg/t3code). The font is
[Inter](https://rsms.me/inter/), under the SIL Open Font License (next to the font file). The icons are from
[Lucide](https://lucide.dev), and the car is a Material symbol.
