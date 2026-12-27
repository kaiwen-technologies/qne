//! Verifies and installs what the registry pipeline produced, through the
//! public API only. The directory holds `root.dsse.json`, `catalog.dsse.json`
//! and the `.wmod` files that `qne-registry/tests/make-interop.js` writes.
//!
//! `cargo run -p qne-package-manager --example verify_registry -- <directory>`

use std::{
    env,
    error::Error,
    fs,
    fs::File,
    io,
    path::{Path, PathBuf},
    process::ExitCode,
    time::SystemTime,
};

use qne_core::{ModuleId, manifest::Platform};
use qne_package_manager::{
    Environment, Limits, Migration, MigrationStep, PackageStore, TrustStore,
};

/// The sample modules have no data to migrate.
struct NoData;

impl Migration for NoData {
    fn holds_data(&mut self, _: &ModuleId) -> io::Result<bool> {
        Ok(false)
    }
    fn erase(&mut self, _: &ModuleId) -> io::Result<()> {
        Ok(())
    }
    fn list(&mut self, _: &ModuleId, _: &Path) -> io::Result<Vec<u64>> {
        Ok(Vec::new())
    }
    fn preserve(&mut self, _: &MigrationStep) -> io::Result<()> {
        Ok(())
    }
    fn migrate(&mut self, _: &MigrationStep) -> io::Result<()> {
        Ok(())
    }
    fn restore(&mut self, _: &MigrationStep) -> io::Result<()> {
        Ok(())
    }
    fn discard(&mut self, _: &MigrationStep) -> io::Result<()> {
        Ok(())
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let input = PathBuf::from(env::args_os().nth(1).ok_or("expected a directory")?);
    let work = tempfile::tempdir()?;
    let now = SystemTime::now();

    // The anchor an app would embed is the signed root envelope.
    let root = fs::read(input.join("root.dsse.json"))?;
    let mut trust = TrustStore::open(&work.path().join("trust"), &root)?;
    trust.update_catalog(&fs::read(input.join("catalog.dsse.json"))?, now)?;
    let catalog = trust.catalog().ok_or("no catalog")?;

    let environment = Environment {
        core_version: "0.1.0".parse()?,
        sdk_version: "0.1.0".parse()?,
        platform: Platform::WindowsX64,
    };
    let mut store = PackageStore::open(&work.path().join("store"), Limits::default())?;
    let mut installed = 0;
    for module in &catalog.modules {
        for release in &module.releases {
            let authorized = trust.authorize(&module.id, &release.version, &environment, now)?;
            let name = format!("{}-{}.wmod", module.id, release.version);
            let package = File::open(input.join(name))?;
            store.install(&authorized, &trust, package, now, &mut NoData)?;
            store.confirm(&module.id, &mut NoData)?;
            let active = store.active(&module.id)?.ok_or("not active")?;
            println!("{} {} active", module.id, active.current.version);
            installed += 1;
        }
    }
    let packages = fs::read_dir(&input)?
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "wmod"))
        .count();
    if installed != 2 || packages != 2 {
        return Err(format!("expected 2 packages, installed {installed} of {packages}").into());
    }
    Ok(())
}
