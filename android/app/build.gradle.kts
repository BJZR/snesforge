plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// The version comes from the Rust workspace manifest so every package produced
// by a release carries the same number. -PVERSION_NAME overrides it.
val cargoManifest = rootProject.file("../Cargo.toml")
val cargoVersion: String = cargoManifest
    .takeIf { it.isFile }
    ?.readText()
    ?.let { text ->
        Regex("(?m)^version\\s*=\\s*\"([^\"]+)\"").find(text)?.groupValues?.get(1)
    }
    ?: "0.0.0"

val appVersionName: String = providers.gradleProperty("VERSION_NAME").orNull ?: cargoVersion

val versionCore = appVersionName.substringBefore('-').substringBefore('+')
    .split('.')
    .map { it.toIntOrNull() ?: 0 }
val appVersionCode: Int = (
    versionCore.getOrElse(0) { 0 } * 10000 +
        versionCore.getOrElse(1) { 0 } * 100 +
        versionCore.getOrElse(2) { 0 }
    ).coerceAtLeast(1)

// Release APKs ship arm64-v8a only by default so the artifact name is honest.
// Build a universal or x86_64 debug APK with -PABIS=arm64-v8a,x86_64.
val targetAbis: List<String> = (providers.gradleProperty("ABIS").orNull ?: "arm64-v8a")
    .split(',')
    .map { it.trim() }
    .filter { it.isNotEmpty() }

// -PskipRust=true builds the Kotlin app against a pre-populated
// app/src/main/jniLibs. Useful for UI work when cargo-ndk is not installed.
val skipRust: Boolean = providers.gradleProperty("skipRust").orNull?.toBoolean() ?: false

val keystorePath = System.getenv("SNESFORGE_KEYSTORE")
val hasReleaseKeystore = !keystorePath.isNullOrBlank()

android {
    namespace = "org.snesforge.app"
    compileSdk = 35
    ndkVersion = "26.1.10909125"

    defaultConfig {
        applicationId = "org.snesforge.app"
        minSdk = 26
        targetSdk = 35
        versionCode = appVersionCode
        versionName = appVersionName

        ndk {
            abiFilters.addAll(targetAbis)
        }
    }

    if (hasReleaseKeystore) {
        signingConfigs {
            create("release") {
                storeFile = File(keystorePath)
                storePassword = System.getenv("SNESFORGE_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("SNESFORGE_KEY_ALIAS")
                keyPassword = System.getenv("SNESFORGE_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
            signingConfig = if (hasReleaseKeystore) {
                signingConfigs.getByName("release")
            } else {
                // Continuous builds use the debug key so the APK stays installable.
                signingConfigs.getByName("debug")
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        buildConfig = false
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

// Build the JNI bridge with cargo-ndk and drop the shared objects into
// src/main/jniLibs, where the Android Gradle Plugin packages them. Cargo's own
// target directory (android/jni/target) is reused, which is also what the
// release workflow caches.
val jniDir = File(rootProject.projectDir, "jni")
val jniLibsDir = File(projectDir, "src/main/jniLibs")

val cargoNdkBuild = tasks.register<Exec>("cargoNdkBuild") {
    group = "build"
    description = "Build the snesforge Rust JNI bridge for the requested ABIs"

    workingDir = rootProject.projectDir
    inputs.dir(File(jniDir, "src"))
    inputs.file(File(jniDir, "Cargo.toml"))
    outputs.dir(jniLibsDir)

    System.getenv("ANDROID_NDK_HOME")?.let { environment("ANDROID_NDK_HOME", it) }

    commandLine(
        buildList {
            add("cargo")
            add("ndk")
            targetAbis.forEach { abi ->
                add("-t")
                add(abi)
            }
            add("-o")
            add(jniLibsDir.absolutePath)
            add("build")
            add("--release")
            add("--manifest-path")
            add(File(jniDir, "Cargo.toml").absolutePath)
        }
    )
}

tasks.matching { task ->
    task.name.startsWith("merge") && task.name.endsWith("JniLibFolders")
}.configureEach {
    if (!skipRust) dependsOn(cargoNdkBuild)
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.activity:activity-ktx:1.9.2")
}
