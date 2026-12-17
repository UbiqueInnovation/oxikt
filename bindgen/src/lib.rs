/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/.
 */

use std::{collections::HashMap, fs::File, io::Write, process::Command};

use anyhow::{bail, Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use fs_err as fs;
use uniffi_bindgen::{BindgenLoader, Component, ComponentInterface};

mod gen_kotlin_multiplatform;
use gen_kotlin_multiplatform::{generate_bindings, Config};

use crate::gen_kotlin_multiplatform::NativeHeaderBindings;

#[derive(Default)]
pub struct KotlinBindingGenerator {
    /// Overrides the `package_name` from `uniffi.toml` for a single crate.
    pub package_name_override: Option<PackageNameOverride>,
}

pub struct PackageNameOverride {
    /// The crate whose package name is overridden. `None` applies it to every component, which
    /// is only meant for UDL mode where there is exactly one.
    pub crate_name: Option<String>,
    pub package_name: String,
}

/// What to generate bindings from and where to write them.
pub struct GenerateOptions {
    /// A library file (`--library`) or a UDL file.
    pub source: Utf8PathBuf,
    /// Proc-macro metadata to add to the UDL's interface. UDL mode only.
    pub lib_file: Option<Utf8PathBuf>,
    /// A flat TOML file merged over every crate's `uniffi.toml`.
    pub config_override: Option<Utf8PathBuf>,
    /// Only write the bindings of this crate.
    pub crate_filter: Option<String>,
    pub settings: GenerationSettings,
}

/// The settings shared by all components of one run.
#[derive(Debug, Default)]
pub struct GenerationSettings {
    pub out_dir: Utf8PathBuf,
    pub try_format_code: bool,
    /// The library name derived from `--library`, used as the default `cdylib_name`.
    pub cdylib: Option<String>,
}

impl KotlinBindingGenerator {
    /// Load the components of `options.source` with `loader` and write their bindings.
    ///
    /// This follows the steps of the library mode `uniffi_bindgen` had before 0.33: load the
    /// configs, update them, derive the FFI functions, then filter by crate and write.
    pub fn generate(&self, loader: &BindgenLoader, options: &GenerateOptions) -> Result<()> {
        let metadata = loader.load_metadata(&options.source)?;
        if let Some(crate_filter) = &options.crate_filter {
            if !metadata.contains_key(crate_filter) {
                bail!(
                    "Crate {crate_filter} not found in {}, found: {}",
                    options.source,
                    metadata.keys().cloned().collect::<Vec<_>>().join(", ")
                );
            }
        }
        let mut cis = loader.load_cis(&options.source, metadata)?;
        if let Some(lib_file) = &options.lib_file {
            for ci in &mut cis {
                uniffi_bindgen::macro_metadata::add_to_ci_from_library(ci, lib_file)?;
            }
        }

        let config_override = options
            .config_override
            .as_deref()
            .map(load_toml_table)
            .transpose()?;
        let mut components = loader.load_components(cis, |_, mut toml| {
            if let (Some(table), Some(config_override)) = (toml.as_table_mut(), &config_override) {
                uniffi_bindgen::merge_toml(table, config_override.clone())?;
            }
            self.new_config(&toml).context("loading toml")
        })?;

        self.update_component_configs(&options.settings, &mut components)?;

        // Derive the FFI functions after the configs had a chance to update any names.
        for c in &mut components {
            c.ci.derive_ffi_funcs()
                .context("Failed to derive FFI functions")?;
        }
        // `load_cis` already gave every CI a copy of every CI, but before the FFI functions
        // were derived. Hand out the derived copies, as library mode did.
        let all_cis = components.iter().map(|c| c.ci.clone()).collect::<Vec<_>>();
        for c in &mut components {
            c.ci.set_all_component_interfaces(all_cis.clone());
        }

        if let Some(crate_filter) = &options.crate_filter {
            components.retain(|c| c.ci.crate_name() == crate_filter);
        }
        fs::create_dir_all(&options.settings.out_dir)?;
        self.write_bindings(&options.settings, &components)
    }

    fn new_config(&self, root_toml: &toml::value::Value) -> Result<Config> {
        Ok(root_toml.clone().try_into()?)
    }

    fn update_component_configs(
        &self,
        settings: &GenerationSettings,
        components: &mut [Component<Config>],
    ) -> Result<()> {
        // Applied before the external package mappings below are derived, so that other
        // components referencing this crate pick up the overridden package.
        if let Some(PackageNameOverride {
            crate_name,
            package_name,
        }) = &self.package_name_override
        {
            let mut matched = false;
            for c in components
                .iter_mut()
                .filter(|c| crate_name.as_deref().is_none_or(|n| n == c.ci.crate_name()))
            {
                c.config.package_name = Some(package_name.clone());
                matched = true;
            }
            if !matched {
                bail!(
                    "Cannot override the package name: crate {} not found",
                    crate_name.as_deref().unwrap_or_default()
                );
            }
        }
        for c in &mut *components {
            c.config
                .package_name
                .get_or_insert_with(|| format!("dev.oxikt.{}", c.ci.namespace()));
            c.config.cdylib_name.get_or_insert_with(|| {
                settings
                    .cdylib
                    .clone()
                    .unwrap_or_else(|| format!("uniffi_{}", c.ci.namespace()))
            });
        }
        // We need to update package names
        let packages = HashMap::<String, String>::from_iter(
            components
                .iter()
                .map(|c| (c.ci.crate_name().to_string(), c.config.package_name())),
        );
        for c in components.iter_mut() {
            for (ext_crate, ext_package) in &packages {
                if ext_crate != c.ci.crate_name()
                    && !c.config.external_packages.contains_key(ext_crate)
                {
                    println!(
                        "Adding external package mapping for crate {} to package {}, for component {}",
                        ext_crate, ext_package, c.ci.crate_name()
                    );
                    c.config
                        .external_packages
                        .insert(ext_crate.to_string(), ext_package.clone());
                }
            }
        }
        Ok(())
    }

    fn write_bindings(
        &self,
        settings: &GenerationSettings,
        components: &[Component<Config>],
    ) -> Result<()> {
        for Component { ci, config, .. } in components {
            let bindings = generate_bindings(config, ci)?;

            write_bindings_target(ci, settings, config, "common", bindings.common);
            write_bindings_target(ci, settings, config, "jvm", bindings.jvm);
            write_bindings_target(ci, settings, config, "android", bindings.android);
            write_bindings_target(ci, settings, config, "native", bindings.native);

            write_headers(ci, &settings.out_dir, bindings.headers);
        }
        Ok(())
    }
}

fn load_toml_table(path: &Utf8Path) -> Result<toml::value::Table> {
    let contents = fs::read_to_string(path)?;
    toml::from_str(&contents).with_context(|| format!("parse toml: {path}"))
}

fn write_bindings_target(
    ci: &ComponentInterface,
    settings: &GenerationSettings,
    config: &Config,
    target: &str,
    content: String,
) {
    let source_set_name = format!("{}Main", target);
    let package_path: Utf8PathBuf = config.package_name().split('.').collect();
    let file_name = format!("{}.{}.kt", ci.namespace(), target);

    let dest_dir = Utf8PathBuf::from(&settings.out_dir)
        .join(source_set_name)
        .join("kotlin")
        .join(package_path);
    let file_path = Utf8PathBuf::from(&dest_dir).join(file_name);

    fs::create_dir_all(dest_dir).unwrap();
    fs::write(&file_path, content).unwrap();

    if settings.try_format_code {
        println!("Code generation complete, formatting with ktlint");
        if let Err(e) = Command::new("ktlint").arg("-F").arg(&file_path).output() {
            println!(
                "Warning: Unable to auto-format {} using ktlint: {e:?}",
                file_path.file_name().unwrap(),
            );
        }
    }
}

fn write_headers(ci: &ComponentInterface, out_dir: &Utf8Path, content: NativeHeaderBindings) {
    let dst_dir = Utf8PathBuf::from(out_dir)
        .join("nativeInterop")
        .join("cinterop")
        .join("headers")
        .join(ci.namespace());
    fs::create_dir_all(&dst_dir).unwrap();
    let file_path = dst_dir.join(format!("{}.h", ci.namespace()));
    let mut f = File::create(file_path).unwrap();
    write!(f, "{}", content.namespace_header).unwrap();

    let common_dir = dst_dir.parent().unwrap().join("common");
    fs::create_dir_all(&common_dir).unwrap();
    let file_path = common_dir.join("common.h");
    let mut f = File::create(file_path).unwrap();
    write!(f, "{}", content.common_header).unwrap();
}
