package dev.oxikt.gradle.plugin.dsl

/** The Cargo profile the crate is built with, see [CargoExtension.profile]. */
enum class CargoProfile {
    /** Cargo's `dev` profile, written to `<target directory>/<target triple>/debug`. */
    Dev,

    /** Cargo's `release` profile (`--release`), written to `<target directory>/<target triple>/release`. */
    Release,
}
