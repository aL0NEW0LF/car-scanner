// Top-level build file where you can add configuration options common to all sub-projects/modules.
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.android.test) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.kotlin.multiplatform) apply false
    // Only its task classes are used, by obd-android (see there).
    alias(libs.plugins.kotlinx.binary.compatibility.validator) apply false
    // Applied by the obd-* modules; configured for all of them below.
    alias(libs.plugins.vanniktech.maven.publish) apply false
}

// Shared Maven coordinates and POM metadata for the OBD library modules (libs/obd-kotlin/*).
// Coordinates come from gradle.properties (OBD_GROUP, OBD_VERSION).
subprojects {
    if (!name.startsWith("obd-")) return@subprojects
    group = providers.gradleProperty("OBD_GROUP").get()
    version = providers.gradleProperty("OBD_VERSION").get()

    // Releases go to a static Maven repository served from GitHub Pages
    // (https://obd.fakhreeddine.dev/maven), not to Maven Central: Central's free tier
    // allows only a few releases a month. Its files live on the `maven-repo` branch; release.yml
    // checks that branch out and passes its path as `obdMavenRepo`, so Gradle adds the new version
    // next to the old ones and updates maven-metadata.xml. Without the property the repository is
    // build/maven-repo, which is what CI publishes to as a dry run.
    pluginManager.withPlugin("maven-publish") {
        extensions.configure<PublishingExtension> {
            repositories {
                maven {
                    name = "githubPages"
                    url = rootProject.uri(providers.gradleProperty("obdMavenRepo").orElse("build/maven-repo").get())
                }
            }
        }
    }

    // com.vanniktech.maven.publish (applied by each obd module) picks what to publish from the
    // module's plugins (Kotlin Multiplatform, or the Android release variant) and adds a sources jar.
    // The API reference is on the website, made from the sources. A release passes the signing key as the
    // Gradle properties signingInMemoryKey and signingInMemoryKeyPassword.
    pluginManager.withPlugin("com.vanniktech.maven.publish") {
        extensions.configure<com.vanniktech.maven.publish.MavenPublishBaseExtension> {
            // Signed so users can check the artifacts came from this project. Only when a key is
            // given, so local and CI publishing work without one; release.yml fails before the build
            // when the key secret is missing.
            if (providers.gradleProperty("signingInMemoryKey").isPresent) signAllPublications()

            pom {
                name.set(project.name)
                // Read late: the module script sets its description after applying the plugin.
                description.set(provider { project.description })
                inceptionYear.set("2026")
                url.set("https://github.com/aL0NEW0LF/car-scanner")
                licenses {
                    license {
                        name.set("The Apache License, Version 2.0")
                        url.set("https://www.apache.org/licenses/LICENSE-2.0.txt")
                        distribution.set("repo")
                    }
                }
                developers {
                    developer {
                        id.set("aL0NEW0LF")
                        name.set("aL0NEW0LF")
                        url.set("https://github.com/aL0NEW0LF")
                    }
                }
                scm {
                    url.set("https://github.com/aL0NEW0LF/car-scanner")
                    connection.set("scm:git:https://github.com/aL0NEW0LF/car-scanner.git")
                    developerConnection.set("scm:git:ssh://git@github.com/aL0NEW0LF/car-scanner.git")
                }
                issueManagement {
                    system.set("GitHub Issues")
                    url.set("https://github.com/aL0NEW0LF/car-scanner/issues")
                }
            }
        }
    }
}
