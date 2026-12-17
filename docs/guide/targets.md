# Targets

The plugin looks at the Kotlin targets you declare in `kotlin { }` and builds the Rust crate for
each of them. You don't have to configure targets separately for the plugin.

| Kotlin target                 | Rust target(s)                                           | Library | Delivered as                 |
| ----------------------------- | -------------------------------------------------------- | ------- | ---------------------------- |
| `jvm()`                       | host (debug), all desktop targets (release)              | dynamic | JVM resources, loaded by JNA |
| `android { }`                 | see [Android](#android)                                  | dynamic | `jniLibs`, loaded by JNA     |
| `iosArm64()`                  | `aarch64-apple-ios`                                      | static  | cinterop                     |
| `iosSimulatorArm64()`         | `aarch64-apple-ios-sim`                                  | static  | cinterop                     |
| `iosX64()`                    | `x86_64-apple-ios`                                       | static  | cinterop                     |
| `macosArm64()`                | `aarch64-apple-darwin`                                   | static  | cinterop                     |
| `linuxX64()` / `linuxArm64()` | `x86_64-unknown-linux-gnu` / `aarch64-unknown-linux-gnu` | static  | cinterop                     |
| `mingwX64()`                  | `x86_64-pc-windows-gnu`                                  | static  | cinterop                     |

A Kotlin target that is not in this table fails the configuration with `Unhandled target`.

## Debug and release builds

Everything is built with Cargo's `dev` profile by default. To build with `--release`, pass the
Gradle property `releaseBuild`:

```bash
./gradlew publish -PreleaseBuild=true
```

The property also changes **which** Rust targets are built for JVM and Android:

|         | Debug                          | Release                                                      |
| ------- | ------------------------------ | ------------------------------------------------------------ |
| JVM     | the host only                  | `aarch64`/`x86_64` for macOS and Linux, `x86_64` for Windows |
| Android | the host architecture's ABI(s) | `arm64-v8a`, `armeabi-v7a`, `x86_64`                         |

So a debug JVM artifact only works on the machine that built it, and a release build needs
toolchains for every desktop platform.

### Release profile for the debug targets

To build optimised libraries for the debug targets only, for example to profile or run the app
locally at full speed, select Cargo's release profile without `-PreleaseBuild=true`:

```kotlin
import dev.oxikt.gradle.plugin.dsl.CargoProfile

cargo {
    profile = CargoProfile.Release
}
```

The JVM target then gets the host's library, Android the [debug ABIs](#debug-abis) and every
declared Kotlin/Native target its own library, all built with `--release` and taken from Cargo's
`<triple>/release` directory. The bindings are generated
from that same host library. The profile defaults to `CargoProfile.Release` with
`-PreleaseBuild=true` and to `CargoProfile.Dev` otherwise. `CargoProfile.Dev` can't be combined with
`-PreleaseBuild=true`. The `cargoBuild<RustTarget><Debug|Release>` tasks keep their names, which
follow `-PreleaseBuild`, whatever the profile.

## JVM

```kotlin
kotlin {
    jvm()
}
```

The dynamic libraries are copied into the `jvmMain` resources under JNA's platform prefix (for
example `darwin-aarch64/libfoo.dylib`). At runtime the bindings load the library from the classpath
by its absolute path, so a library with the same name in the working directory or on the library
search path is not loaded in its place. To load a different library file instead, set the system
property `uniffi.component.<namespace>.libraryOverride` to its name or path.

For a release build, Cargo needs a C toolchain and linker for each foreign platform. On macOS,
the CI uses [`messense/macos-cross-toolchains`](https://github.com/messense/homebrew-macos-cross-toolchains)
and `mingw-w64` and sets the usual Cargo variables, for example:

```bash
CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc
AR_x86_64_unknown_linux_gnu=x86_64-linux-gnu-ar
CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc
```

See [`.github/workflows/publish.yml`](https://github.com/UbiqueInnovation/oxikt/blob/main/.github/workflows/publish.yml)
for the full set. Alternatively, a target can be built with
[`cross`](https://github.com/cross-rs/cross):

```kotlin
cargo {
    compilations.linuxX64 { useCross = true }
}
```

For a JVM-only project, see
[`examples/jvm-only`](https://github.com/UbiqueInnovation/oxikt/tree/main/examples/jvm-only).

## Android

Android support is built on the Android Kotlin Multiplatform library plugin (AGP 9). Apply it next
to the Kotlin Multiplatform plugin and configure Android inside `kotlin { }`:

```kotlin
plugins {
    kotlin("multiplatform")
    id("com.android.kotlin.multiplatform.library") version "9.3.1"
    id("dev.oxikt.gradle.plugin") version "1.5.0"
}

kotlin {
    android {
        namespace = "com.example.quickstart"
        compileSdk = 36
        minSdk = 21
    }
}
```

The libraries are handed to AGP as generated `jniLibs`.

!!! note "Migrating from 1.0.x"
Older versions used `com.android.library` with `androidTarget { }` and a top-level
`android { }` block. Both are replaced by the setup above. `minSdk` and `compileSdk` are now set
directly in `kotlin { android { } }` instead of in a `defaultConfig { }` block.

### Host tests

If you enable Android host tests with `withHostTest { }`, the plugin also builds the crate for your
machine and puts it on the host test classpath, so unit tests can call Rust without a device.

Host tests use the Android builds of your dependencies, which only contain libraries for the
Android ABIs. That includes the runtime and every other library with Rust bindings. The plugin
therefore appends their JVM builds to the end of the test classpath. The Android builds come first,
so only the libraries for your machine are taken from the JVM builds, not their classes. The JVM
builds come from:

- the dependencies of the `jvm()` target, if the module has one
- `dev.oxikt:runtime-jvm`, unless `addRuntime` is off
- the `uniffiAndroidHostTestLibraries` configuration

Add a library to `uniffiAndroidHostTestLibraries` if the module has no `jvm()` target, or if only
`androidMain` depends on it. Their dependencies aren't added, so list each library with Rust
bindings:

```kotlin
dependencies {
    uniffiAndroidHostTestLibraries("com.example:other-library-jvm:1.0.0")
    uniffiAndroidHostTestLibraries(project(":other-module"))
}
```

#### Modules without the plugin

A module that doesn't apply the plugin, but uses libraries with Rust bindings, needs the same for
its host tests. Use the versions the libraries were built with:

```kotlin
val hostLibraries by configurations.creating { isTransitive = false }

dependencies {
    hostLibraries("dev.oxikt:runtime-jvm:1.5.0")
    hostLibraries("com.example:other-library-jvm:1.0.0")
}

kotlin.sourceSets.getByName("androidHostTest").dependencies {
    implementation("net.java.dev.jna:jna:5.19.1")
}

androidComponents {
    onVariants { variant ->
        variant.hostTests.values.forEach { hostTest ->
            hostTest.configureTestTask { it.classpath += hostLibraries }
        }
    }
}
```

### NDK

The Android targets are compiled with the NDK's clang. By default the plugin picks the newest NDK
in `$ANDROID_HOME/ndk`, and falls back to `$ANDROID_NDK_ROOT`. To pin a version:

```kotlin
cargo {
    ndkVersion = "28.1.13356709"
}
```

### Debug ABIs

In builds without `-PreleaseBuild=true` the plugin compiles for the ABI(s) matching your machine:
`arm64-v8a` on ARM hosts, and `x86_64` plus `arm64-v8a` on x86 hosts. To compile only what your
device needs:

```bash
./gradlew :app:assembleDebug -PandroidAbis=arm64-v8a
```

or, permanently:

```kotlin
cargo {
    androidDebugAbis.add("arm64-v8a")
}
```

Both accept `arm64-v8a`, `armeabi-v7a` and `x86_64`. Release builds always include all three. To
build the debug ABIs with Cargo's release profile, see
[Release profile for the debug targets](#release-profile-for-the-debug-targets).

## Kotlin/Native

Each native target links a static library through cinterop. The plugin generates a `.def` file per
target that points at the library and the generated C headers, and adds a cinterop named
`uniffi-cinterop` to the target's `main` compilation.

Remember to set `kotlin.mpp.enableCInteropCommonization=true`, see
[Getting started](getting-started.md#3-enable-cinterop-commonization).

Apple targets can only be built on macOS. If the same build script also runs on Linux or Windows
CI, guard them:

```kotlin
import dev.oxikt.gradle.plugin.model.RustHost

kotlin {
    if (RustHost.Platform.MacOS.isCurrent) {
        iosArm64()
        iosSimulatorArm64()
        macosArm64()
    }
}
```

### Linking with Rust's linker

The linker bundled with Kotlin/Native is sometimes older than the LLVM your Rust toolchain uses,
and fails to link the Rust objects. `useRustUpLinker()` makes a compilation link with the `lld`
that ships with your active Rust toolchain instead:

```kotlin
import dev.oxikt.gradle.plugin.extensions.useRustUpLinker

kotlin {
    mingwX64 {
        compilations.getByName("test") {
            useRustUpLinker()
        }
    }
}
```

The examples and tests in this repository use it for `mingwX64` test binaries and for the Apple
targets.
