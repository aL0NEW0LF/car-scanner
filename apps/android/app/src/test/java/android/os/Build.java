package android.os;

/** Stands in for Android's in the unit tests, where its fields would be null: see CarScannerHarness. */
public class Build {
    public static final String MANUFACTURER = "Test";
    public static final String MODEL = "Phone";

    public static class VERSION {
        public static final String RELEASE = "16";
        public static final int SDK_INT = 36;
        public static final int SDK_INT_FULL = 3600000;
        public static final String CODENAME = "REL";
    }

    public static class VERSION_CODES {
    }
}
