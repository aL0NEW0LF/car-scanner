const IDLE = 820;
const REVVED = 4200;
const LIMITER = 6500;

/** The two bytes a car sends for its engine speed: quarters of a revolution per minute. */
export function encodeRpm(rpm: number): [high: number, low: number] {
	const quarters = Math.round(rpm * 4);
	return [quarters >> 8, quarters & 0xff];
}

export function decodeRpm(high: number, low: number): number {
	return (high * 256 + low) / 4;
}

export function toHex(byte: number): string {
	return byte.toString(16).toUpperCase().padStart(2, '0');
}

/** A toy petrol engine: it idles, and revs up to the limiter while the throttle is open. */
export class Engine {
	/** Last reading, taken about eight times a second like a scan tool does. */
	rpm = $state(IDLE);

	#throttle = $state(false);
	#speed = IDLE;
	#running = false;

	constructor(rpm = IDLE) {
		this.rpm = this.#speed = rpm;
	}

	get throttle() {
		return this.#throttle;
	}

	/** While the engine isn't started, as with reduced motion, the reading jumps instead of climbing. */
	set throttle(open: boolean) {
		if (open === this.#throttle) return;
		this.#throttle = open;
		if (!this.#running) this.rpm = this.#speed = open ? REVVED : IDLE;
	}

	/** Runs the engine until the returned function is called. */
	start(): () => void {
		this.#running = true;
		let frame = 0;
		let last = performance.now();
		let lastReading = 0;
		let fuelCutUntil = 0;

		const tick = (now: number) => {
			const seconds = Math.min(now - last, 50) / 1000;
			last = now;

			if (this.#speed >= LIMITER) fuelCutUntil = now + 90;
			const revving = this.throttle && now > fuelCutUntil;
			const target = revving ? LIMITER * 1.25 : IDLE + 12 * Math.sin(now / 260);
			this.#speed += (target - this.#speed) * (1 - Math.exp(-seconds * (revving ? 1.9 : 2.6)));

			if (now - lastReading >= 120) {
				lastReading = now;
				this.rpm = decodeRpm(...encodeRpm(this.#speed));
			}
			frame = requestAnimationFrame(tick);
		};

		frame = requestAnimationFrame(tick);
		return () => {
			this.#running = false;
			cancelAnimationFrame(frame);
		};
	}
}
