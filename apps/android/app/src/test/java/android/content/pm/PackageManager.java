package android.content.pm;

/** Stands in for Android's in the unit tests, for the app's version: see CarScannerHarness. */
public class PackageManager {
    public PackageInfo getPackageInfo(String name, int flags) {
        PackageInfo info = new PackageInfo();
        info.versionName = "0.0.0";
        return info;
    }
}
