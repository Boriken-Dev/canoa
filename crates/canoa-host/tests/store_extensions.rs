//! The six built-in stores, run through the contract suite on worlds that serve each publisher's documents in the shape
//! the publisher serves them, with a stand-in program for the bytes.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::Arc;

use canoa::store::{Action, InstallTools, PlanRequest, Platform, ProgramStore, StoreSettings};
use canoa_antigravity::AgyStore;
use canoa_claude::ClaudeStore;
use canoa_codex::CodexStore;
use canoa_grok::GrokStore;
use canoa_host::store::contract::{Fixture, Variant, World, WorldTransport, run, standin_bytes};
use canoa_host::store::tools::LocalTools;
use canoa_opencode::OpenCodeStore;
use canoa_pi::PiStore;
use coqui_acp_api::guatiao::Status;
use sha2::{Digest, Sha256, Sha512};

fn standin() -> PathBuf {
    let exe = std::env::current_exe().expect("test path");
    let dir = exe
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let name = if cfg!(windows) {
        "version_standin.exe"
    } else {
        "version_standin"
    };
    let path = dir.join("examples").join(name);
    assert!(
        path.is_file(),
        "build the examples first: cargo build -p canoa-host --examples"
    );
    path
}

fn host() -> Platform {
    Platform::new(std::env::consts::OS, std::env::consts::ARCH)
}

fn windows() -> bool {
    cfg!(windows)
}

fn sha256(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

fn sha512(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha512::digest(bytes))
}

fn tar_gz(entries: &[(&str, Vec<u8>, u32)]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut builder = tar::Builder::new(gz);
    for (path, data, mode) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(*mode);
        header.set_cksum();
        builder
            .append_data(&mut header, path, data.as_slice())
            .expect("entry");
    }
    builder.into_inner().expect("tar").finish().expect("gz")
}

fn zip(entries: &[(&str, Vec<u8>, u32)]) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        for (path, data, mode) in entries {
            let options = zip::write::SimpleFileOptions::default().unix_permissions(*mode);
            writer.start_file(*path, options).expect("start");
            writer.write_all(data).expect("write");
        }
        writer.finish().expect("finish");
    }
    buffer.into_inner()
}

/// What a variant does to a published file's bytes: `(bytes served, bytes the digest is computed over)`.
fn tamper(variant: Variant, good: Vec<u8>) -> (Vec<u8>, Vec<u8>) {
    match variant {
        Variant::Mismatch => {
            let mut bad = good.clone();
            bad.extend_from_slice(b"tampered");
            (bad, good)
        }
        Variant::Moved => {
            let mut other = good;
            other.extend_from_slice(b"republished");
            (other.clone(), other)
        }
        _ => (good.clone(), good),
    }
}

fn exit_of(variant: Variant) -> u32 {
    if variant == Variant::WillNotRun { 7 } else { 0 }
}

fn finish(world: &mut World, variant: Variant) {
    if variant == Variant::DownloadFails {
        world.fail_big(4096);
    }
    if variant == Variant::Slow {
        world.slow();
    }
}

/// One file of a release the fixture's catalog lists, for the platform `key` (the suite's own when none).
struct Listed {
    version: &'static str,
    channels: &'static [&'static str],
    key: Option<String>,
    url: String,
    path: String,
    launch: String,
    executable: bool,
    bytes: usize,
    check: serde_json::Value,
}

/// The `canoa.releases/1` document of `files` (the newest first), a release listing each platform its files are for.
fn releases_doc(files: &[Listed]) -> String {
    let own = format!(
        "{}-{}",
        if windows() { "windows" } else { "linux" },
        if std::env::consts::ARCH == "aarch64" {
            "aarch64"
        } else {
            "x86_64"
        }
    );
    let mut channels = serde_json::Map::new();
    let mut releases: Vec<serde_json::Value> = Vec::new();
    for file in files {
        for channel in file.channels {
            channels.insert((*channel).to_owned(), file.version.into());
        }
        let mut part = serde_json::json!({"uri": file.url, "path": file.path, "bytes": file.bytes, "check": file.check});
        if file.executable {
            part["executable"] = true.into();
        }
        let mut platform = serde_json::json!({"parts": [part]});
        if !file.launch.is_empty() {
            platform["launch"] = file.launch.clone().into();
        }
        let key = file.key.clone().unwrap_or_else(|| own.clone());
        match releases
            .iter_mut()
            .find(|release| release["version"] == file.version)
        {
            Some(release) => release["platforms"][key] = platform,
            None => releases.push(serde_json::json!({
                "version": file.version,
                "channels": file.channels,
                "platforms": {key: platform},
            })),
        }
    }
    serde_json::json!({"format": "canoa.releases/1", "channels": channels, "releases": releases})
        .to_string()
}

/// What reads `document` as a store's catalogs do.
fn reader(document: String) -> canoa_host::store::tools::ReleasesReader {
    Arc::new(move || Ok(document.clone()))
}

fn suite(fixture: &dyn Fixture, store: Arc<dyn ProgramStore>) {
    let failures = run(store, fixture);
    assert!(failures.is_empty(), "{failures:#?}");
}

// --- Claude Code -----------------------------------------------------------------------------

struct ClaudeFixture(PathBuf);

impl ClaudeFixture {
    fn key() -> &'static str {
        match (windows(), std::env::consts::ARCH) {
            (true, "aarch64") => "win32-arm64",
            (true, _) => "win32-x64",
            (false, "aarch64") => "linux-arm64",
            (false, _) => "linux-x64",
        }
    }
}

impl Fixture for ClaudeFixture {
    fn older(&self) -> String {
        "1.0.0".into()
    }
    fn newer(&self) -> String {
        "2.0.0".into()
    }
    fn platform(&self) -> Platform {
        host()
    }
    fn auto_update_var(&self) -> Option<String> {
        Some("DISABLE_AUTOUPDATER".into())
    }

    fn world(&self, variant: Variant) -> World {
        self.build(variant).0
    }

    fn releases(&self, variant: Variant) -> Option<String> {
        Some(releases_doc(&self.build(variant).1))
    }
}

impl ClaudeFixture {
    fn build(&self, variant: Variant) -> (World, Vec<Listed>) {
        let base = "https://downloads.claude.ai/claude-code-releases";
        let mut world = World::new();
        let mut listed = Vec::new();
        world.put(format!("{base}/latest"), b"2.0.0\n".to_vec());
        world.put(format!("{base}/stable"), b"1.0.0\n".to_vec());
        for version in ["1.0.0", "2.0.0"] {
            let line = format!("{version} (Claude Code)");
            let exit = if version == "2.0.0" {
                exit_of(variant)
            } else {
                0
            };
            let good = standin_bytes(&self.0, &line, exit, Some("DISABLE_AUTOUPDATER"));
            let (served, digested) = if version == "2.0.0" {
                tamper(variant, good)
            } else {
                (good.clone(), good)
            };
            let binary = if windows() { "claude.exe" } else { "claude" };
            let manifest = serde_json::json!({
                "version": version,
                "platforms": { Self::key(): { "binary": binary, "checksum": sha256(&digested), "size": served.len() } },
            });
            world.put(
                format!("{base}/{version}/manifest.json"),
                manifest.to_string().into_bytes(),
            );
            listed.push(Listed {
                version,
                key: None,
                channels: if version == "2.0.0" {
                    &["latest"]
                } else {
                    &["stable"]
                },
                url: format!("{base}/{version}/{}/{binary}", Self::key()),
                path: binary.to_owned(),
                launch: binary.to_owned(),
                executable: true,
                bytes: served.len(),
                check: serde_json::json!({"sha256": sha256(&digested)}),
            });
            world.put(format!("{base}/{version}/{}/{binary}", Self::key()), served);
        }
        finish(&mut world, variant);
        listed.reverse();
        (world, listed)
    }
}

#[test]
fn the_claude_store_passes_every_check() {
    suite(
        &ClaudeFixture(standin()),
        Arc::new(Direct::<ClaudeStore>::new()),
    );
}

// --- Codex -------------------------------------------------------------------------------------

struct CodexFixture(PathBuf);

impl CodexFixture {
    fn triple() -> String {
        let arch = if std::env::consts::ARCH == "aarch64" {
            "aarch64"
        } else {
            "x86_64"
        };
        let os = if windows() {
            "pc-windows-msvc"
        } else {
            "unknown-linux-musl"
        };
        format!("{arch}-{os}")
    }
}

impl Fixture for CodexFixture {
    fn older(&self) -> String {
        "1.0.0".into()
    }
    fn newer(&self) -> String {
        "2.0.0".into()
    }
    fn platform(&self) -> Platform {
        host()
    }
    fn auto_update_var(&self) -> Option<String> {
        None
    }

    fn world(&self, variant: Variant) -> World {
        self.build(variant).0
    }

    fn releases(&self, variant: Variant) -> Option<String> {
        Some(releases_doc(&self.build(variant).1))
    }
}

impl CodexFixture {
    fn build(&self, variant: Variant) -> (World, Vec<Listed>) {
        let mut world = World::new();
        let mut listed = Vec::new();
        let asset = format!("codex-package-{}.tar.gz", Self::triple());
        let mut channel_assets = Vec::new();
        for version in ["1.0.0", "2.0.0"] {
            let exit = if version == "2.0.0" {
                exit_of(variant)
            } else {
                0
            };
            let exe = standin_bytes(&self.0, &format!("codex-cli {version}"), exit, None);
            let name = if windows() {
                "bin/codex.exe"
            } else {
                "bin/codex"
            };
            let good = tar_gz(&[
                (name, exe, 0o755),
                ("codex-package.json", b"{}".to_vec(), 0o644),
                ("codex-resources/voice/a", b"x".to_vec(), 0o644),
            ]);
            let (served, digested) = if version == "2.0.0" {
                tamper(variant, good)
            } else {
                (good.clone(), good)
            };
            let digest = sha256(&digested);
            let base = format!("https://releases.openai.com/codex/releases/{version}");
            world.put(
                format!("{base}/codex-package_SHA256SUMS"),
                format!("{digest}  {asset}\n").into_bytes(),
            );
            listed.push(Listed {
                version,
                key: None,
                channels: if version == "2.0.0" { &["latest"] } else { &[] },
                url: format!("{base}/{asset}"),
                path: asset.clone(),
                launch: String::new(),
                executable: false,
                bytes: served.len(),
                check: serde_json::json!({"sha256": digest}),
            });
            world.put(format!("{base}/{asset}"), served);
            if version == "2.0.0" {
                channel_assets
                    .push(serde_json::json!({"name": asset, "digest": format!("sha256:{digest}")}));
            }
        }
        let channel = serde_json::json!({"tag_name": "rust-v2.0.0", "assets": channel_assets});
        world.put(
            "https://releases.openai.com/codex/channels/latest",
            channel.to_string().into_bytes(),
        );
        finish(&mut world, variant);
        listed.reverse();
        (world, listed)
    }
}

#[test]
fn the_codex_store_passes_every_check() {
    suite(
        &CodexFixture(standin()),
        Arc::new(Direct::<CodexStore>::new()),
    );
}

// --- Grok --------------------------------------------------------------------------------------

struct GrokFixture(PathBuf);

impl Fixture for GrokFixture {
    fn older(&self) -> String {
        "1.0.0".into()
    }
    fn newer(&self) -> String {
        "2.0.0".into()
    }
    fn platform(&self) -> Platform {
        host()
    }
    fn auto_update_var(&self) -> Option<String> {
        Some("GROK_DISABLE_AUTOUPDATER".into())
    }

    fn world(&self, variant: Variant) -> World {
        self.build(variant).0
    }

    fn releases(&self, variant: Variant) -> Option<String> {
        Some(releases_doc(&self.build(variant).1))
    }
}

impl GrokFixture {
    fn build(&self, variant: Variant) -> (World, Vec<Listed>) {
        let mut world = World::new();
        let mut listed = Vec::new();
        world.put("https://x.ai/cli/stable", b"2.0.0\n".to_vec());
        let os = if windows() { "windows" } else { "linux" };
        let arch = if std::env::consts::ARCH == "aarch64" {
            "aarch64"
        } else {
            "x86_64"
        };
        let suffix = if windows() { ".exe" } else { "" };
        for version in ["1.0.0", "2.0.0"] {
            let exit = if version == "2.0.0" {
                exit_of(variant)
            } else {
                0
            };
            let bytes = standin_bytes(
                &self.0,
                &format!("grok {version} (abc123)"),
                exit,
                Some("GROK_DISABLE_AUTOUPDATER"),
            );
            listed.push(Listed {
                version,
                key: None,
                channels: if version == "2.0.0" { &["stable"] } else { &[] },
                url: format!("https://x.ai/cli/grok-{version}-{os}-{arch}{suffix}"),
                path: format!("grok{suffix}"),
                launch: format!("grok{suffix}"),
                executable: true,
                bytes: bytes.len(),
                check: serde_json::json!({"unverified": "xAI publishes no checksum for Grok"}),
            });
            world.put(
                format!("https://x.ai/cli/grok-{version}-{os}-{arch}{suffix}"),
                bytes,
            );
        }
        finish(&mut world, variant);
        listed.reverse();
        (world, listed)
    }
}

#[test]
fn the_grok_store_passes_every_check_and_says_its_download_is_not_verified() {
    suite(
        &GrokFixture(standin()),
        Arc::new(Direct::<GrokStore>::new()),
    );
    let store = GrokStore::default_instance();
    let fixture = GrokFixture(standin());
    let transport = WorldTransport::new(fixture.world(Variant::Normal));
    let tools = LocalTools::new(transport, store.describe().expect("info").endpoints)
        .releases_from(fixture.releases(Variant::Normal).map(reader))
        .into_object();
    let plan = store
        .plan(
            PlanRequest::new(Action::Install, host()),
            tools,
            &canoa::reach::NoReach,
        )
        .expect("plan");
    assert!(
        plan.notices.iter().any(|n| n.starts_with("Not verified")),
        "{:?}",
        plan.notices
    );
    assert!(
        plan.steps.iter().any(|s| s.contains("not verified")),
        "{:?}",
        plan.steps
    );
}

// --- Antigravity -----------------------------------------------------------------------------

struct AgyFixture(PathBuf);

impl AgyFixture {
    fn manifest_name() -> String {
        let os = if windows() { "windows" } else { "linux" };
        let arch = if std::env::consts::ARCH == "aarch64" {
            "arm64"
        } else {
            "amd64"
        };
        format!("{os}_{arch}")
    }
}

impl Fixture for AgyFixture {
    fn older(&self) -> String {
        "1.0.0".into()
    }
    fn newer(&self) -> String {
        "2.0.0".into()
    }
    fn platform(&self) -> Platform {
        host()
    }
    fn auto_update_var(&self) -> Option<String> {
        Some("AGY_CLI_DISABLE_AUTO_UPDATE".into())
    }

    fn world(&self, variant: Variant) -> World {
        self.build(variant).0
    }

    fn releases(&self, variant: Variant) -> Option<String> {
        Some(releases_doc(&self.build(variant).1))
    }
}

impl AgyFixture {
    fn build(&self, variant: Variant) -> (World, Vec<Listed>) {
        let mut world = World::new();
        let exit = exit_of(variant);
        let exe = standin_bytes(&self.0, "2.0.0", exit, Some("AGY_CLI_DISABLE_AUTO_UPDATE"));
        let good = if windows() {
            exe
        } else {
            tar_gz(&[("antigravity", exe, 0o755)])
        };
        let (served, digested) = tamper(variant, good);
        let url = format!(
            "https://storage.googleapis.com/antigravity-public/antigravity-cli/2.0.0-1/{}",
            if windows() { "cli.exe" } else { "cli.tar.gz" }
        );
        let manifest =
            serde_json::json!({"version": "2.0.0", "url": url, "sha512": sha512(&digested)});
        world.put(format!("https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/{}.json", Self::manifest_name()), manifest.to_string().into_bytes());
        let listed = vec![Listed {
            version: "2.0.0",
            key: None,
            channels: &["stable"],
            url: url.clone(),
            path: if windows() { "agy.exe" } else { "agy.tar.gz" }.to_owned(),
            launch: if windows() { "agy.exe" } else { "" }.to_owned(),
            executable: windows(),
            bytes: served.len(),
            check: serde_json::json!({"sha512": sha512(&digested)}),
        }];
        world.put(url, served);
        finish(&mut world, variant);
        (world, listed)
    }
}

#[test]
fn the_agy_store_passes_every_check_and_refuses_a_version_the_publisher_no_longer_serves() {
    suite(&AgyFixture(standin()), Arc::new(Direct::<AgyStore>::new()));
    let store = AgyStore::default_instance();
    let fixture = AgyFixture(standin());
    let transport = WorldTransport::new(fixture.world(Variant::Normal));
    let tools = LocalTools::new(transport, store.describe().expect("info").endpoints)
        .releases_from(fixture.releases(Variant::Normal).map(reader))
        .into_object();
    let mut request = PlanRequest::new(Action::Install, host());
    request.version = Some("1.0.0".to_owned());
    let error = store
        .plan(request, tools, &canoa::reach::NoReach)
        .expect_err("pinned");
    assert_eq!(error.status, Status::GUATIAO_ERR_UNSUPPORTED);
    assert!(
        error.message().contains("lists the release 1.0.0"),
        "only the build the catalog lists can be named: {}",
        error.message()
    );
}

// --- Pi ----------------------------------------------------------------------------------------

struct PiFixture(PathBuf);

impl Fixture for PiFixture {
    fn older(&self) -> String {
        "1.0.0".into()
    }
    fn newer(&self) -> String {
        "2.0.0".into()
    }
    fn platform(&self) -> Platform {
        host()
    }
    fn auto_update_var(&self) -> Option<String> {
        Some("PI_SKIP_VERSION_CHECK".into())
    }

    fn world(&self, variant: Variant) -> World {
        self.build(variant).0
    }

    fn releases(&self, variant: Variant) -> Option<String> {
        Some(releases_doc(&self.build(variant).1))
    }
}

impl PiFixture {
    fn build(&self, variant: Variant) -> (World, Vec<Listed>) {
        let mut world = World::new();
        world.put(
            "https://registry.npmjs.org/@earendil-works/pi-coding-agent/latest",
            br#"{"version":"2.0.0"}"#.to_vec(),
        );
        let node_v = "24.22.2";
        world.put(
            "https://nodejs.org/dist/index.json",
            format!(r#"[{{"version":"v{node_v}","lts":"Krypton"}}]"#).into_bytes(),
        );
        let os = if windows() { "win" } else { "linux" };
        let arch = if std::env::consts::ARCH == "aarch64" {
            "arm64"
        } else {
            "x64"
        };
        let top = format!("node-v{node_v}-{os}-{arch}");
        // The stand-in is the Node: it prints Pi's version for any arguments, and exits 0 for npm's.
        let node = standin_bytes(&self.0, "2.0.0", exit_of(variant), None);
        let (archive, name) = if windows() {
            (
                zip(&[
                    (&format!("{top}/node.exe"), node, 0o755),
                    (
                        &format!("{top}/node_modules/npm/bin/npm-cli.js"),
                        b"//".to_vec(),
                        0o644,
                    ),
                ]),
                format!("{top}.zip"),
            )
        } else {
            (
                tar_gz(&[
                    (&format!("{top}/bin/node"), node, 0o755),
                    (
                        &format!("{top}/lib/node_modules/npm/bin/npm-cli.js"),
                        b"//".to_vec(),
                        0o644,
                    ),
                ]),
                format!("{top}.tar.gz"),
            )
        };
        let (served, digested) = tamper(variant, archive);
        let base = format!("https://nodejs.org/dist/v{node_v}");
        world.put(
            format!("{base}/SHASUMS256.txt"),
            format!("{}  {name}\n", sha256(&digested)).into_bytes(),
        );
        // Pi's release is the package's version; its file is the Node archive the catalog takes from Node's own.
        let listed = vec![Listed {
            version: "2.0.0",
            key: None,
            channels: &["latest"],
            url: format!("{base}/{name}"),
            path: name.clone(),
            launch: String::new(),
            executable: false,
            bytes: served.len(),
            check: serde_json::json!({"sha256": sha256(&digested)}),
        }];
        world.put(format!("{base}/{name}"), served);
        finish(&mut world, variant);
        (world, listed)
    }
}

#[test]
fn the_pi_store_passes_every_check() {
    suite(&PiFixture(standin()), Arc::new(Direct::<PiStore>::new()));
}

// --- Plumbing ----------------------------------------------------------------------------------

// --- OpenCode ----------------------------------------------------------------------------------

struct OpenCodeFixture(PathBuf);

impl OpenCodeFixture {
    const API: &'static str = "https://api.github.com/repos/anomalyco/opencode/releases";
    const DOWNLOADS: &'static str = "https://github.com/anomalyco/opencode/releases/download";

    /// The archive the publisher names for `platform`, and whether it is a zip.
    fn asset(platform: &Platform) -> (String, bool) {
        let os = if platform.os == "windows" {
            "windows"
        } else {
            "linux"
        };
        let arch = if platform.arch == "aarch64" {
            "arm64"
        } else {
            "x64"
        };
        let zipped = platform.os == "windows";
        (
            format!(
                "opencode-{os}-{arch}.{}",
                if zipped { "zip" } else { "tar.gz" }
            ),
            zipped,
        )
    }

    /// A world that serves `versions` for every platform the store is measured on, and the catalog that lists them for the platform
    /// the suite runs on.
    fn world_of(&self, variant: Variant, versions: &[&'static str]) -> (World, Vec<Listed>) {
        let mut world = World::new();
        let mut listed = Vec::new();
        let newest = versions.last().copied().expect("a version");
        for version in versions {
            let exit = if *version == newest {
                exit_of(variant)
            } else {
                0
            };
            let mut assets = Vec::new();
            for os in ["windows", "linux"] {
                for arch in ["x86_64", "aarch64"] {
                    let platform = Platform::new(os, arch);
                    let (name, zipped) = Self::asset(&platform);
                    let exe =
                        standin_bytes(&self.0, version, exit, Some("OPENCODE_DISABLE_AUTOUPDATE"));
                    let file = if zipped { "opencode.exe" } else { "opencode" };
                    let good = if zipped {
                        zip(&[(file, exe, 0o755)])
                    } else {
                        tar_gz(&[(file, exe, 0o755)])
                    };
                    let (served, digested) = if *version == newest {
                        tamper(variant, good)
                    } else {
                        (good.clone(), good)
                    };
                    assets.push(serde_json::json!({
                        "name": name,
                        "size": served.len(),
                        "digest": format!("sha256:{}", sha256(&digested)),
                    }));
                    {
                        listed.push(Listed {
                            version,
                            key: Some(format!("{os}-{arch}")),
                            channels: if *version == newest { &["stable"] } else { &[] },
                            url: format!("{}/v{version}/{name}", Self::DOWNLOADS),
                            path: name.clone(),
                            launch: String::new(),
                            executable: false,
                            bytes: served.len(),
                            check: serde_json::json!({"sha256": sha256(&digested)}),
                        });
                    }
                    world.put(format!("{}/v{version}/{name}", Self::DOWNLOADS), served);
                }
            }
            let document = serde_json::json!({"tag_name": format!("v{version}"), "assets": assets})
                .to_string()
                .into_bytes();
            world.put(format!("{}/tags/v{version}", Self::API), document.clone());
            if *version == newest {
                world.put(format!("{}/latest", Self::API), document);
            }
        }
        finish(&mut world, variant);
        listed.reverse();
        (world, listed)
    }
}

impl Fixture for OpenCodeFixture {
    fn older(&self) -> String {
        "1.0.0".into()
    }
    fn newer(&self) -> String {
        "2.0.0".into()
    }
    fn platform(&self) -> Platform {
        host()
    }
    fn auto_update_var(&self) -> Option<String> {
        Some("OPENCODE_DISABLE_AUTOUPDATE".into())
    }

    fn world(&self, variant: Variant) -> World {
        self.world_of(variant, &["1.0.0", "2.0.0"]).0
    }

    fn releases(&self, variant: Variant) -> Option<String> {
        Some(releases_doc(&self.world_of(variant, &["1.0.0", "2.0.0"]).1))
    }
}

#[test]
fn the_opencode_store_passes_every_check() {
    suite(
        &OpenCodeFixture(standin()),
        Arc::new(Direct::<OpenCodeStore>::new()),
    );
}

#[test]
fn the_opencode_store_plans_the_archive_and_digest_the_release_lists_for_each_platform() {
    let fixture = OpenCodeFixture(standin());
    let store = OpenCodeStore::default_instance();
    let info = store.describe().expect("info");
    assert!(!info.platforms.is_empty());
    let tools = || {
        let (world, listed) = fixture.world_of(Variant::Normal, &["1.0.0", "2.0.0"]);
        LocalTools::new(WorldTransport::new(world), info.endpoints.clone())
            .releases_from(Some(reader(releases_doc(&listed))))
            .into_object()
    };
    for platform in info.platforms.clone() {
        let (name, _) = OpenCodeFixture::asset(&platform);
        let plan = store
            .plan(
                PlanRequest::new(Action::Install, platform.clone()),
                tools(),
                &canoa::reach::NoReach,
            )
            .unwrap_or_else(|error| panic!("{platform:?}: {}", error.message()));
        assert_eq!(plan.version.as_deref(), Some("2.0.0"), "{platform:?}");
        let [download] = plan.downloads.as_slice() else {
            panic!("{platform:?}: {:?}", plan.downloads);
        };
        assert_eq!(
            download.uri,
            format!("{}/v2.0.0/{name}", OpenCodeFixture::DOWNLOADS),
            "{platform:?}"
        );
        assert!(
            matches!(&download.check, canoa::store::Check::Sha256 { value } if value.len() == 64),
            "{platform:?}: {:?}",
            download.check
        );
        assert!(
            plan.notices
                .iter()
                .all(|notice| !notice.starts_with("Not verified")),
            "{platform:?}: {:?}",
            plan.notices
        );
    }
    // A version a person names is read from its own tag.
    let mut request = PlanRequest::new(Action::Install, host());
    request.version = Some("1.0.0".to_owned());
    let plan = store
        .plan(request, tools(), &canoa::reach::NoReach)
        .expect("a named version");
    assert_eq!(plan.version.as_deref(), Some("1.0.0"));
    // A release that lists no archive for the platform is refused with the reason.
    let mut request = PlanRequest::new(Action::Install, Platform::new("freebsd", "x86_64"));
    request.version = None;
    let error = store
        .plan(request, tools(), &canoa::reach::NoReach)
        .expect_err("unsupported");
    assert_eq!(error.status, Status::GUATIAO_ERR_UNSUPPORTED);
}

/// A built-in store used directly, as the host holds it.
struct Direct<S>(S);

trait DefaultInstance: Sized {
    fn default_instance() -> Self;
}

macro_rules! direct {
    ($store:ty) => {
        impl DefaultInstance for $store {
            fn default_instance() -> Self {
                <$store>::from(StoreSettings::default())
            }
        }
    };
}

direct!(ClaudeStore);
direct!(CodexStore);
direct!(GrokStore);
direct!(AgyStore);
direct!(PiStore);
direct!(OpenCodeStore);

impl<S: DefaultInstance> Direct<S> {
    fn new() -> Self {
        Self(S::default_instance())
    }
}

impl<S: ProgramStore + DefaultInstance> ProgramStore for Direct<S> {
    fn describe(
        &self,
    ) -> Result<canoa::store::StoreInfo, coqui_acp_api::guatiao::library::ProviderError> {
        self.0.describe()
    }
    fn program(
        &self,
        q: canoa::store::ProgramQuery,
        s: coqui_acp_api::guatiao::library::Object<dyn coqui_acp_api::ProcessSpawner>,
        t: coqui_acp_api::guatiao::library::Object<dyn canoa::store::InstallTools>,
        reach: &dyn canoa::reach::HostReach,
    ) -> Result<canoa::store::ProgramReport, coqui_acp_api::guatiao::library::ProviderError> {
        self.0.program(q, s, t, reach)
    }
    fn latest(
        &self,
        q: canoa::store::LatestQuery,
        t: coqui_acp_api::guatiao::library::Object<dyn canoa::store::InstallTools>,
        reach: &dyn canoa::reach::HostReach,
    ) -> Result<canoa::store::LatestReport, coqui_acp_api::guatiao::library::ProviderError> {
        self.0.latest(q, t, reach)
    }
    fn plan(
        &self,
        r: PlanRequest,
        t: coqui_acp_api::guatiao::library::Object<dyn canoa::store::InstallTools>,
        reach: &dyn canoa::reach::HostReach,
    ) -> Result<canoa::store::InstallPlan, coqui_acp_api::guatiao::library::ProviderError> {
        self.0.plan(r, t, reach)
    }
    fn apply(
        &self,
        r: canoa::store::ApplyRequest,
        s: coqui_acp_api::guatiao::library::Object<dyn coqui_acp_api::ProcessSpawner>,
        t: coqui_acp_api::guatiao::library::Object<dyn canoa::store::InstallTools>,
        p: coqui_acp_api::guatiao::library::Object<dyn canoa::store::InstallPrompter>,
        reach: &dyn canoa::reach::HostReach,
    ) -> Result<canoa::store::ApplyOutcome, coqui_acp_api::guatiao::library::ProviderError> {
        self.0.apply(r, s, t, p, reach)
    }
}
