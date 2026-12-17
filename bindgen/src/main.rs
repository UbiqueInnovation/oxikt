use std::{env, path::PathBuf};

/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/.
 */
use anyhow::Context;
use camino::Utf8PathBuf;
use clap::Parser;
use uniffi_bindgen::{
    cargo_metadata::CrateConfigSupplier, BindgenLoader, BindgenPaths, BindgenPathsLayer,
    CargoMetadataOptions, GlobalConfig,
};
use uniffi_bindgen_kotlin_multiplatform::{
    GenerateOptions, GenerationSettings, KotlinBindingGenerator, PackageNameOverride,
};

#[derive(Parser)]
#[clap(name = "uniffi-bindgen")]
#[clap(version = clap::crate_version!())]
#[clap(propagate_version = true)]
struct Cli {
    /// Directory in which to write generated files. Default is same folder as .udl file.
    #[clap(long, short)]
    out_dir: Option<Utf8PathBuf>,

    /// Path to the optional uniffi config file.
    /// If not provided, uniffi-bindgen will try to guess it from the UDL's file location.
    #[clap(long, short)]
    config: Option<Utf8PathBuf>,

    /// Extract proc-macro metadata from a native lib (cdylib or staticlib) for this crate.
    #[clap(long, short)]
    lib_file: Option<Utf8PathBuf>,

    /// Pass in a cdylib path rather than a UDL file.
    #[clap(long = "library")]
    library_mode: bool,

    /// Only generate bindings for this crate. With a UDL file, it must be the crate the
    /// UDL file belongs to.
    #[clap(long = "crate")]
    crate_name: Option<String>,

    /// Override the `package_name` from `uniffi.toml` for the crate selected by `--crate`.
    /// When `--library` is passed without `--crate`, the crate is derived from the library
    /// file name.
    #[clap(long)]
    package_name: Option<String>,

    #[clap(long = "format", default_value_t = false)]
    try_format_code: bool,

    /// Path to the UDL file, or cdylib if `library-mode` is specified.
    source: Utf8PathBuf,

    /// Whether we should exclude dependencies when running "cargo metadata".
    /// This will mean external types may not be resolved if they are implemented in crates
    /// outside of this workspace.
    /// This can be used in environments when all types are in the namespace and fetching
    /// all sub-dependencies causes obscure platform specific problems.
    #[clap(long)]
    metadata_no_deps: bool,
}

fn get_cargo_path() -> PathBuf {
    if let Ok(cargo_var) = env::var("CARGO") {
        return PathBuf::from(cargo_var);
    }

    if let Ok(path) = which::which("cargo") {
        return path;
    }

    if let Ok(home) = env::var("CARGO_HOME") {
        let mut cargo_path = PathBuf::from(home);
        cargo_path.push("bin");
        cargo_path.push(format!("cargo{}", env::consts::EXE_SUFFIX));

        if cargo_path.exists() {
            return cargo_path;
        }
    }

    if let Ok(mut home) = home::cargo_home() {
        home.push("bin");
        home.push(format!("cargo{}", env::consts::EXE_SUFFIX));

        if home.exists() {
            return home;
        }
    }

    PathBuf::from("cargo")
}

fn main() -> anyhow::Result<()> {
    let Cli {
        out_dir,
        config,
        lib_file,
        library_mode,
        crate_name,
        source,
        try_format_code,
        metadata_no_deps,
        package_name,
    } = Cli::parse();

    let package_name_override = package_name
        .map(|package_name| -> anyhow::Result<_> {
            let crate_name = match &crate_name {
                Some(crate_name) => Some(crate_name.clone()),
                None if library_mode => Some(
                    uniffi_bindgen::calc_cdylib_name(&source)
                        .with_context(|| {
                            format!("cannot derive the crate name from {source}, pass --crate")
                        })?
                        .to_owned(),
                ),
                None => None,
            };
            Ok(PackageNameOverride {
                crate_name,
                package_name,
            })
        })
        .transpose()?;

    let binding_generator = KotlinBindingGenerator {
        package_name_override,
    };

    let mut paths = BindgenPaths::default();
    let (out_dir, cdylib) = if library_mode {
        if lib_file.is_some() {
            panic!("--lib-file is not compatible with --library.")
        }
        let out_dir = out_dir.expect("--out-dir is required when using --library");

        let mut cmd = cargo_metadata::MetadataCommand::new();
        cmd.cargo_path(get_cargo_path());
        if metadata_no_deps {
            cmd.no_deps();
        }
        let metadata = cmd.exec().context("error running cargo metadata")?;
        paths.add_layer(CrateConfigSupplier::from_cargo_metadata(
            metadata,
            CargoMetadataOptions {
                no_deps: metadata_no_deps,
                ..Default::default()
            },
        ));
        let cdylib = uniffi_bindgen::calc_cdylib_name(&source).map(ToOwned::to_owned);
        (out_dir, cdylib)
    } else {
        // The crate of a UDL file is the one around it, `<crate root>/src/<name>.udl`.
        let crate_root = uniffi_bindgen::guess_crate_root(&source)
            .context("Failed to guess crate root")?
            .to_owned();
        let out_dir = match out_dir {
            Some(out_dir) => out_dir,
            None => source
                .parent()
                .context("UDL file has no parent folder")?
                .to_owned(),
        };
        paths.add_layer(UdlCrateRoot(crate_root));
        let cdylib = lib_file
            .as_deref()
            .and_then(uniffi_bindgen::calc_cdylib_name)
            .map(ToOwned::to_owned);
        (out_dir, cdylib)
    };

    // `--config` keeps its old meaning, a flat TOML merged over every crate's `uniffi.toml`, so
    // the loader gets no global config.
    let loader = BindgenLoader::new(paths, GlobalConfig::default());
    binding_generator.generate(
        &loader,
        &GenerateOptions {
            source,
            lib_file,
            config_override: config,
            crate_filter: crate_name,
            settings: GenerationSettings {
                out_dir,
                try_format_code,
                cdylib,
            },
        },
    )
}

/// Resolves every crate to the root of the crate that holds the UDL file.
struct UdlCrateRoot(Utf8PathBuf);

impl BindgenPathsLayer for UdlCrateRoot {
    fn get_crate_root(&self, _crate_name: &str) -> Option<Utf8PathBuf> {
        Some(self.0.clone())
    }
}
