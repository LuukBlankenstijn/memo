plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val repo: File = rootDir.parentFile
val rustOut = layout.buildDirectory.dir("rust")
val rustJniLibs = rustOut.map { it.dir("jniLibs") }
val rustBindings = rustOut.map { it.dir("kotlin") }
val abis = listOf("arm64-v8a", "armeabi-v7a", "x86_64")

val cargoNdk by tasks.registering(Exec::class) {
    workingDir = repo
    inputs.files(fileTree(repo) { include("core/**", "agent/**", "device-id/**", "bindings/**", "Cargo.toml", "Cargo.lock"); exclude("**/target/**") })
    outputs.dir(rustJniLibs)
    val targets = abis.flatMap { listOf("-t", it) }
    commandLine(
        listOf("cargo", "ndk") + targets +
            listOf("--platform", "31", "-o", rustJniLibs.get().asFile.path, "build", "--release", "-p", "memo-ffi"),
    )
}

val uniffiBindgen by tasks.registering(Exec::class) {
    dependsOn(cargoNdk)
    workingDir = repo
    inputs.dir(rustJniLibs)
    outputs.dir(rustBindings)
    commandLine(
        "cargo", "run", "-p", "uniffi-bindgen", "--",
        "generate", rustJniLibs.get().file("arm64-v8a/libmemo_ffi.so").asFile.path,
        "--language", "kotlin", "--no-format", "--out-dir", rustBindings.get().asFile.path,
    )
}

android {
    namespace = "nl.luukblankenstijn.memo"
    compileSdk = 36
    buildToolsVersion = "36.0.0"

    val version = Regex("""\[workspace\.package]\s*version = "([^"]+)"""").find(rootDir.resolve("../Cargo.toml").readText())!!.groupValues[1]
    val (major, minor, patch) = version.split(".").map { it.toInt() }

    defaultConfig {
        applicationId = "nl.luukblankenstijn.memo"
        minSdk = 31
        targetSdk = 36
        versionCode = maxOf(1, major * 10000 + minor * 100 + patch)
        versionName = version
        buildConfigField("String", "DEFAULT_DOMAIN", "\"${System.getenv("MEMO_DOMAIN") ?: "luukblankenstijn.nl"}\"")
    }

    signingConfigs {
        create("release") {
            System.getenv("MEMO_KEYSTORE")?.let { storeFile = file(it) }
            storePassword = System.getenv("MEMO_KEYSTORE_PASSWORD")
            keyAlias = "memo"
            keyPassword = System.getenv("MEMO_KEYSTORE_PASSWORD")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
        }
    }

    splits {
        abi {
            isEnable = true
            reset()
            include(*abis.toTypedArray())
            isUniversalApk = false
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    sourceSets["main"].apply {
        java.srcDir(rustBindings)
        java.srcDir(repo.resolve("tokens/gen"))
        jniLibs.srcDir(rustJniLibs)
        jniLibs.srcDir(System.getenv("MEMO_SYNCTHING_LIBS") ?: error("Run the build inside nix develop .#android"))
    }

    packaging {
        jniLibs.useLegacyPackaging = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    jvmToolchain(17)
}

tasks.named("preBuild") {
    dependsOn(uniffiBindgen)
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2025.10.01")
    implementation(composeBom)
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.4")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.4")
    implementation("androidx.lifecycle:lifecycle-process:2.9.4")
    implementation("androidx.work:work-runtime-ktx:2.10.5")
    implementation("androidx.glance:glance-appwidget:1.1.1")
    implementation("androidx.glance:glance-material3:1.1.1")
    implementation("sh.calvin.reorderable:reorderable:3.1.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}
