import type { Attachment } from 'svelte/attachments';

const reducedMotion = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

/**
 * Marks an element that starts below the screen with `data-reveal="waiting"`, and with "shown" once it
 * scrolls into view, for CSS to animate. Without JavaScript or with reduced motion it is never marked,
 * so the element must look finished without the attribute.
 */
export const reveal: Attachment<HTMLElement> = (node) => {
	if (reducedMotion() || node.getBoundingClientRect().top < innerHeight) return;

	node.dataset.reveal = 'waiting';
	const observer = new IntersectionObserver(
		([entry]) => {
			if (!entry.isIntersecting) return;
			node.dataset.reveal = 'shown';
			observer.disconnect();
		},
		{ rootMargin: '0px 0px -18% 0px' }
	);
	observer.observe(node);
	return () => observer.disconnect();
};

/** Calls `start` each time the element comes into view, and the function it returns when it leaves. */
export function whileVisible(start: () => () => void): Attachment<HTMLElement> {
	return (node) => {
		if (reducedMotion()) return;

		let stop: (() => void) | undefined;
		const observer = new IntersectionObserver(([entry]) => {
			stop?.();
			stop = entry.isIntersecting ? start() : undefined;
		});
		observer.observe(node);
		return () => {
			observer.disconnect();
			stop?.();
		};
	};
}
