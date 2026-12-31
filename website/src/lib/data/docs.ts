/** Which part of a library's README a page shows. */
export type Readme = {
	file: 'kotlin' | 'rust';
	/** Headings, as in the README. Without them, the page is the whole README. */
	sections?: string[];
	/** Starts with what the README says before its first heading. */
	intro?: boolean;
};

export type DocPage = {
	/** Path under /docs/. A page without `readme` is src/docs/<slug>.md. */
	slug: string;
	title: string;
	description: string;
	readme?: Readme;
};

export type DocGroup = {
	title: string;
	pages: DocPage[];
	links?: { title: string; href: string }[];
};

export const docGroups: DocGroup[] = [
	{
		title: 'Getting started',
		pages: [
			{
				slug: 'install',
				title: 'Install and connect',
				description: 'Install the app, plug in the adapter, connect. Or try a demo car.'
			},
			{
				slug: 'adapters',
				title: 'Adapters',
				description: 'Which adapters work, what clones lack, and what has been tested.'
			},
			{
				slug: 'troubleshooting',
				title: 'Troubleshooting',
				description: 'When the adapter or the car does not answer, and how to report it.'
			}
		]
	},
	{
		title: 'Using the app',
		pages: [
			{
				slug: 'live-and-trips',
				title: 'Live values and trips',
				description: 'The dashboard, recording a drive, and exporting it as CSV.'
			},
			{
				slug: 'fault-codes',
				title: 'Fault codes',
				description: 'Read, understand and clear the codes, and see the self-tests.'
			},
			{
				slug: 'used-car-check',
				title: 'Used-car check',
				description: 'Look for codes that were cleared just before a sale.'
			},
			{
				slug: 'modules',
				title: 'Modules',
				description: "Find the car's other computers and read their fault codes."
			},
			{
				slug: 'car-data',
				title: 'Car data',
				description: 'Oil temperature, gear and other values beyond the standard ones.'
			},
			{
				slug: 'console',
				title: 'Console',
				description: 'Send raw ELM327 and OBD requests.'
			},
			{
				slug: 'safety',
				title: 'Safety',
				description: 'What the app can change in a car, and what it asks first.'
			}
		]
	},
	{
		title: 'Kotlin library',
		pages: [
			{
				slug: 'kotlin',
				title: 'Installation',
				description: 'The four modules, the Maven repository and the supported protocols.',
				readme: { file: 'kotlin', intro: true, sections: ['Installation', 'Protocol support'] }
			},
			{
				slug: 'kotlin/quick-start',
				title: 'Quick start',
				description: 'Connect, read values and fault codes, and handle missing answers.',
				readme: { file: 'kotlin', sections: ['Quick start'] }
			},
			{
				slug: 'kotlin/adapters',
				title: 'Connecting to adapters',
				description: 'Wi-Fi and Bluetooth LE adapters, and finding out what one can do.',
				readme: {
					file: 'kotlin',
					sections: ['Wi-Fi adapters', 'Bluetooth LE adapters', 'What the adapter can do']
				}
			},
			{
				slug: 'kotlin/modules',
				title: 'Other modules (UDS)',
				description: 'Read the gearbox, ABS, airbag and others when you know their addresses.',
				readme: { file: 'kotlin', sections: ['Other modules (UDS)'] }
			},
			{
				slug: 'kotlin/signal-sets',
				title: 'Manufacturer data (OBDb)',
				description: 'Decode values beyond the standard with OBDb signal sets.',
				readme: { file: 'kotlin', sections: ['Manufacturer data (OBDb signal sets)'] }
			},
			{
				slug: 'kotlin/recording',
				title: 'Recording and replaying',
				description: 'Turn a session with a real car into a test that needs no car.',
				readme: { file: 'kotlin', sections: ['Recording and replaying sessions'] }
			},
			{
				slug: 'kotlin/behaviour',
				title: 'How it behaves',
				description: 'Cancellation, several ECUs, clones, the write guard and privacy.',
				readme: { file: 'kotlin', sections: ['What it does differently', 'Privacy', 'Standards'] }
			}
		],
		// Dokka's site, next to this one on the same domain.
		links: [{ title: 'API reference', href: '/kotlin/api/' }]
	},
	{
		title: 'Rust library',
		pages: [
			{
				slug: 'rust',
				title: 'obdii',
				description: 'The Rust port that the desktop app will use. Just started.',
				readme: { file: 'rust' }
			}
		]
	}
];

export const docPages = docGroups.flatMap((group) =>
	group.pages.map((page) => ({ ...page, group: group.title, href: docHref(page.slug) }))
);

export function docHref(slug: string): string {
	return `/docs/${slug}/`;
}
