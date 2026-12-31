pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}
plugins {
    id("org.gradle.toolchains.foojay-resolver-convention") version "1.0.0"
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "car scanner"
include(":app")
project(":app").projectDir = file("apps/android/app")

// Tests of the app's screens on an emulator, run by CI on the release APK.
include(":screen-tests")
project(":screen-tests").projectDir = file("apps/android/screen-tests")

// The open-source OBD library. Everything under libs/obd-kotlin/ is self-contained (it never depends on :app),
// so it can later be moved to its own repository with `git subtree split --prefix=libs/obd-kotlin`.
include(":obd-core", ":obd-android", ":obd-simulator", ":obd-signalsets")
project(":obd-core").projectDir = file("libs/obd-kotlin/core")
project(":obd-android").projectDir = file("libs/obd-kotlin/android")
project(":obd-simulator").projectDir = file("libs/obd-kotlin/simulator")
project(":obd-signalsets").projectDir = file("libs/obd-kotlin/signalsets")
