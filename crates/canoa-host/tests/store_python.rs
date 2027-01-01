//! The Python store against the real standalone build of its release for the platform this runs on: the archive is downloaded,
//! checked against the digest the release publishes, unpacked and run.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use canoa::store::engine::Engine;
use canoa::store::recipe::Recipe;
use canoa::store::{
    Action, ApplyRequest, InstallPrompter, InstallTools as _, PlanRequest, Platform, Progress,
    StoreSettings,
};
use canoa_host::store::tools::{HttpTransport, LocalTools, ReleasesReader};
use canoa_python::{PYTHON_RELEASES, PythonRecipe, catalog_from_release};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::{LoginAnswer, LoginForm, ProcessSpawner};
use coqui_acp_harness::LocalSpawner;

/// Selected assets of the release the catalog is made from, with the digests GitHub publishes for them.
const LISTING: &str = canoa_python::testing::RELEASE;

struct Prompter(Mutex<Vec<String>>);

impl canoa::store::InstallPrompterOffers for Prompter {}

impl InstallPrompter for Prompter {
    fn say(&self, line: &str) -> Result<(), ProviderError> {
        self.0.lock().expect("lines").push(line.to_owned());
        Ok(())
    }
    fn progress(&self, _progress: Progress) -> Result<(), ProviderError> {
        Ok(())
    }
    fn ask(&self, _form: LoginForm) -> Result<LoginAnswer, ProviderError> {
        Err(ProviderError::new(
            coqui_acp_api::guatiao::Status::GUATIAO_ERR_UNSUPPORTED,
            "no one to ask",
        ))
    }
    fn cancelled(&self) -> Result<bool, ProviderError> {
        Ok(false)
    }
}

/// Downloads the real build for this platform (about 25 MB) and runs the installed interpreter. It reaches the network, so it runs
/// on request: `cargo test -p canoa-host --test store_python -- --ignored --nocapture`.
#[test]
#[ignore = "downloads the real standalone build from GitHub"]
fn the_real_build_installs_and_runs() {
    let listing: serde_json::Value = serde_json::from_str(LISTING).expect("the listing");
    let origin = PYTHON_RELEASES.trim_end_matches('/');
    let catalog = catalog_from_release(origin, &listing)
        .expect("a catalog")
        .to_json();
    let reader: ReleasesReader = Arc::new(move || Ok(catalog.clone()));
    let engine = Engine::new(PythonRecipe, StoreSettings::default());
    let staging = std::env::temp_dir().join(format!("canoa-python-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).expect("a staging folder");
    let tools = LocalTools::new(
        Arc::new(HttpTransport::default()),
        PythonRecipe.info().endpoints,
    )
    .releases_from(Some(reader))
    .granted(&staging)
    .into_object();
    let platform = Platform::new(std::env::consts::OS, std::env::consts::ARCH);
    let plan = engine
        .plan(&PlanRequest::new(Action::Install, platform), &tools)
        .expect("a plan");
    let request = ApplyRequest::new(plan, staging.to_string_lossy());
    let spawner: coqui_acp_api::guatiao::library::Object<dyn ProcessSpawner> =
        LocalSpawner::new().files(&staging).into_object();
    let prompter = Prompter(Mutex::new(Vec::new())).into_object();
    let outcome = engine
        .apply(&request, &spawner, &tools, &prompter)
        .unwrap_or_else(|error| panic!("the install failed: {}", error.message));
    let launch = PathBuf::from(outcome.launch.expect("a launch").path);
    println!("installed {:?} at {}", outcome.version, launch.display());
    let output = std::process::Command::new(&launch)
        .args(["-c", "import sys; print(sys.version)"])
        .output()
        .expect("the interpreter runs");
    println!("{}", String::from_utf8_lossy(&output.stdout));
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).starts_with("3.13."),
        "{output:?}"
    );
    let _ = std::fs::remove_dir_all(&staging);
}
