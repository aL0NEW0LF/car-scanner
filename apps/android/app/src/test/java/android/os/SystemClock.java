package android.os;

/** Stands in for Android's in the unit tests, where the time would always be 0: see CarScannerHarness. */
public final class SystemClock {
    public static long elapsedRealtime() {
        return System.nanoTime() / 1000000L;
    }

    public static long uptimeMillis() {
        return elapsedRealtime();
    }
}
