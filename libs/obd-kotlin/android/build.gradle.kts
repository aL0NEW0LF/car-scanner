import com.vanniktech.maven.publish.AndroidSingleVariantLibrary
import com.vanniktech.maven.publish.JavadocJar
import com.vanniktech.maven.publish.SourcesJar
import kotlinx.validation.KotlinApiBuildTask
import kotlinx.validation.KotlinApiCompareTask
import org.jetbrains.kotlin.gradle.tasks.KotlinJvmCompile

plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.vanniktech.maven.publish)
}

description = "Android Bluetooth Classic (SPP) and Bluetooth LE transports for ELM327 adapters, for use with obd-core."

android {
    namespace = "io.github.al0new0lf.obd.android"
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }
    defaultConfig {
        minSdk = 23
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
}

kotlin {
    explicitApi()
}

// An empty Javadoc jar, as the other obd modules have: the API reference is on the website. By default, AGP would
// generate one with a Dokka of its own.
mavenPublishing {
    configure(AndroidSingleVariantLibrary(javadocJar = JavadocJar.Empty(), sourcesJar = SourcesJar.Sources(), variant = "release"))
}

// Public API snapshot in api/, same format and task names as the other obd modules:
// `checkKotlinAbi` fails when the API changes, `updateKotlinAbi` accepts the change.
// Kotlin's built-in abiValidation() doesn't see AGP 9's built-in Kotlin compilation yet (its dump
// comes out empty), so this uses the standalone validator's tasks on the compiled release classes.
val apiFileName = "${project.name}.api"
val dumpKotlinAbi = tasks.register<KotlinApiBuildTask>("dumpKotlinAbi") {
    description = "Dumps the public API of the release classes into build/abi."
    inputClassesDirs.from(
        tasks.named<KotlinJvmCompile>("compileReleaseKotlin").flatMap { it.destinationDirectory }
    )
    outputApiFile.set(layout.buildDirectory.file("abi/$apiFileName"))
}
val checkKotlinAbi = tasks.register<KotlinApiCompareTask>("checkKotlinAbi") {
    group = "verification"
    description = "Checks that the public API matches api/$apiFileName."
    projectApiFile.set(layout.projectDirectory.file("api/$apiFileName"))
    generatedApiFile.set(dumpKotlinAbi.flatMap { it.outputApiFile })
}
tasks.register<Copy>("updateKotlinAbi") {
    group = "verification"
    description = "Writes the current public API to api/$apiFileName."
    from(dumpKotlinAbi.flatMap { it.outputApiFile })
    into(layout.projectDirectory.dir("api"))
}
tasks.named("check") { dependsOn(checkKotlinAbi) }

dependencies {
    api(project(":obd-core"))
    implementation(libs.kotlinx.coroutines.core)
    implementation(libs.androidx.annotation)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}
