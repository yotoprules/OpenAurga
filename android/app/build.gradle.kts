plugins {
    id("com.android.application")
}

val root = rootDir.parentFile

// The version of all programs is in the Cargo.toml at the top.
val number = Regex("""^version = "(\d+)\.(\d+)\.(\d+)"""", RegexOption.MULTILINE)
    .find(root.resolve("Cargo.toml").readText())!!.groupValues.drop(1).map(String::toInt)

android {
    namespace = "io.github.yotoprules.openaurga"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.yotoprules.openaurga"
        minSdk = 26
        targetSdk = 36
        versionCode = number[0] * 10000 + number[1] * 100 + number[2]
        versionName = number.joinToString(".")
    }

    buildFeatures {
        buildConfig = true
    }

    // Android only updates an app with one that has the same signature, so the key must never change.
    // Without it, the release build can't be installed over a published one.
    val key = System.getenv("OPENAURGA_KEYSTORE")
    if (key != null) {
        signingConfigs.create("release") {
            storeFile = file(key)
            storePassword = System.getenv("OPENAURGA_KEYSTORE_PASSWORD")
            keyAlias = "openaurga"
            keyPassword = storePassword
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // Written by build.sh.
    sourceSets["main"].jniLibs.directories.add(root.resolve("target/android/lib").path)
    sourceSets["main"].assets.directories.add(root.resolve("target/android/assets").path)

    lint {
        abortOnError = true
        checkDependencies = false
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
