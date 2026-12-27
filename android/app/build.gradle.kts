import org.gradle.process.ExecOperations
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.roborazzi)
}

val ndkRelease = "27.2.12479018"
val rustAbis = listOf("arm64-v8a")

android {
    ndkVersion = ndkRelease
    namespace = "dev.nyx.android"
    compileSdk = 35
    buildToolsVersion = "35.0.0"

    defaultConfig {
        applicationId = "dev.nyx.android"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        // Those the Rust library is built for: on any other the app would start and never reach a Mac.
        ndk { abiFilters += rustAbis }
    }

    buildTypes {
        debug {
            buildConfigField("boolean", "SAMPLES", "true")
        }
        // The one for every day. It has the key of the debug build, so that either can be installed over the other.
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.getByName("debug")
            // With -Pnyx.samples it has the sample content too, to measure with.
            buildConfigField("boolean", "SAMPLES", providers.gradleProperty("nyx.samples").isPresent.toString())
        }
    }

    // The words are set to English whatever the phone speaks, so no language may be left out.
    bundle { language { enableSplit = false } }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            all {
                it.maxHeapSize = "2g"
                it.systemProperty("robolectric.graphicsMode", "NATIVE")
                it.systemProperty("robolectric.pixelCopyRenderMode", "hardware")
            }
        }
    }

    lint {
        // Newer versions of these need compileSdk 36 or later; see libs.versions.toml.
        disable += setOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "OldTargetApi")
        // The Rust library is built for phones and tablets alone.
        disable += "ChromeOsAbiSupport"
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_17
    }
}

composeCompiler {
    stabilityConfigurationFiles.add(layout.projectDirectory.file("compose-stability.conf"))
}

// The Rust library that reaches the Mac: built from android/core, and packed as if it lay in jniLibs.
val rustCore = tasks.register<RustCoreTask>("buildRustCore") {
    core = layout.projectDirectory.dir("../core")
    sources.from(
        fileTree("../core") { exclude("target/**") },
        fileTree("../../crates/nyx-remote") { include("Cargo.toml", "src/**") },
    )
    abis = rustAbis
    minSdk = android.defaultConfig.minSdk
    ndk = androidComponents.sdkComponents.sdkDirectory.map { it.dir("ndk/$ndkRelease") }
}

// For EndToEndTest, which needs the library as this computer has it.
tasks.withType<Test>().configureEach {
    systemProperty("java.library.path", file("../core/target/debug").path)
    inputs.property("endToEnd", System.getenv("NYX_END_TO_END").orEmpty())
}

// A Mac to try the app with, for the machine this is built on: ../../target/debug/examples/fake_mac.
tasks.register<Exec>("buildFakeMac") {
    workingDir = file("../..")
    environment("PATH", "${System.getProperty("user.home")}/.cargo/bin:${System.getenv("PATH")}")
    if (System.getenv("CARGO_BUILD_JOBS") == null) environment("CARGO_BUILD_JOBS", "2")
    commandLine("/usr/bin/env", "cargo", "build", "--locked", "-p", "nyx-remote", "--example", "fake_mac")
}

androidComponents.onVariants { variant ->
    variant.sources.jniLibs?.addGeneratedSourceDirectory(rustCore, RustCoreTask::libraries)
}

roborazzi {
    outputDir = layout.buildDirectory.dir("outputs/roborazzi")
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.window.core)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.zxing.core)

    debugImplementation(libs.compose.ui.test.manifest)
    debugImplementation(libs.compose.ui.tooling)

    testImplementation(platform(libs.compose.bom))
    testImplementation(libs.compose.ui.test.junit4)
    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.roborazzi)
    testImplementation(libs.roborazzi.compose)
}

/** Builds the crate in [core] with cargo-ndk, one library for each of [abis]. */
abstract class RustCoreTask @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Internal
    abstract val core: DirectoryProperty

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection

    @get:Input
    abstract val abis: ListProperty<String>

    @get:Input
    abstract val minSdk: Property<Int>

    /** Its folder is named after its version, so the path says all there is to know. */
    @get:Internal
    abstract val ndk: DirectoryProperty

    @get:Input
    val ndkPath: Provider<String> get() = ndk.map { it.asFile.path }

    @get:OutputDirectory
    abstract val libraries: DirectoryProperty

    @TaskAction
    fun build() {
        val ndkFolder = ndk.get().asFile
        if (!ndkFolder.resolve("source.properties").isFile) {
            throw GradleException("The Rust library needs the Android NDK at $ndkFolder. Install it with: sdkmanager \"ndk;${ndkFolder.name}\"")
        }
        // Android Studio does not have the PATH of a shell.
        val cargoBin = File(System.getProperty("user.home"), ".cargo/bin")
        val path = listOf(cargoBin.path, System.getenv("PATH").orEmpty()).joinToString(File.pathSeparator)
        if (path.split(File.pathSeparator).none { File(it, "cargo-ndk").canExecute() }) {
            throw GradleException("The Rust library needs cargo-ndk. Install Rust from https://rustup.rs, then run: cargo install cargo-ndk && rustup target add aarch64-linux-android")
        }
        val targets = abis.get().flatMap { listOf("-t", it) }
        exec.exec {
            workingDir = core.get().asFile
            environment("PATH", path)
            environment("ANDROID_NDK_HOME", ndkFolder.path)
            // The Mac this is built on is shared with other builds.
            if (System.getenv("CARGO_BUILD_JOBS") == null) environment("CARGO_BUILD_JOBS", "2")
            commandLine(
                listOf("/usr/bin/env", "cargo", "ndk") + targets +
                    listOf("-P", minSdk.get().toString(), "-o", libraries.get().asFile.path) +
                    listOf("build", "--release", "--locked"),
            )
        }
    }
}
