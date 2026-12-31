plugins {
    alias(libs.plugins.android.test)
}

// Goes through the screens of the app as it is installed, by the texts on them. A module of its own, not
// apps/android/app/src/androidTest: those tests run inside the app, so they need its signing key and a build that R8
// left alone, and the APK that users get is neither. See .github/scripts/test-screens.sh.
android {
    namespace = "io.github.al0new0lf.carscanner.screentests"
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }

    defaultConfig {
        minSdk = 31
        targetSdk = 37
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    targetProjectPath = ":app"
    // The tests run in their own process, not in the app's: they work with any APK of it, however signed.
    experimentalProperties["android.experimental.self-instrumenting"] = true

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
}

dependencies {
    implementation(libs.junit)
    implementation(libs.androidx.test.runner)
    implementation(libs.androidx.test.uiautomator)
}
