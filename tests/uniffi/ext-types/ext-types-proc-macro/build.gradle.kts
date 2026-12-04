plugins {
    id("uniffi-tests-from-library")
}

kotlin {
    sourceSets {
        commonMain {
            dependencies {
                implementation(libs.ktor.client.core)
                api(project(":examples:custom-types"))
                api(project(":tests:uniffi:ext-types:custom-types"))
                api(project(":tests:uniffi:ext-types:uniffi-one"))
            }
        }
    }
}

dependencies {
    // The Rust libraries of the fixtures it depends on, for the Android host tests.
    "uniffiAndroidHostTestLibraries"(project(":tests:uniffi:ext-types:custom-types"))
    "uniffiAndroidHostTestLibraries"(project(":tests:uniffi:ext-types:uniffi-one"))
}
