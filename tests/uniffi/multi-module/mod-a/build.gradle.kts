plugins {
    id("uniffi-tests-from-library")
}

uniffi {
    bindgenFromPath(rootProject.layout.projectDirectory.dir("bindgen"))

    generateFromLibrary {
        packageName = "module_a"
        metadataNoDeps = true
    }
}

kotlin {
    sourceSets {
        commonMain {
            dependencies {
                implementation(project(":tests:uniffi:multi-module:rust-common"))
            }
        }
    }
}

dependencies {
    // The Rust libraries of the fixtures it depends on, for the Android host tests.
    "uniffiAndroidHostTestLibraries"(project(":tests:uniffi:multi-module:rust-common"))
}
