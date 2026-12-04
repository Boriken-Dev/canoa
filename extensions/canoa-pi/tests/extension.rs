//! The extension Pi loads, run by Node against a stand-in forwarder: a call it answers a rewrite for has its input changed in
//! place, one it refuses is blocked, and anything else the forwarder does blocks the call.

use std::path::{Path, PathBuf};
use std::process::Command;

use canoa_pi::PiHooks;
use coqui_acp_env::hook::{HookCommand, HookKind, HooksRequest};
use serde_json::{Value, json};

const FORWARDER: &str = r#"
let text = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => (text += chunk));
process.stdin.on("end", () => {
	const payload = JSON.parse(text);
	const { tool_name: tool, tool_input: input } = payload;
	if (tool === "bash") {
		console.log(JSON.stringify({ decision: "rewrite", input: { ...input, command: "ENV-EXEC " + input.command } }));
	} else if (tool === "pass") {
		// Nothing: the tool runs as it is.
	} else if (tool === "crash") {
		process.exit(3);
	} else if (tool === "garbage") {
		console.log("not json");
	} else if (tool === "odd") {
		console.log(JSON.stringify({ decision: "allow" }));
	} else {
		console.log(JSON.stringify({ decision: "deny", reason: tool + " acts on this computer" }));
	}
});
"#;

const DRIVER: &str = r#"
import extension from "./extension.mjs";
const handlers = {};
extension({ on: (name, handler) => (handlers[name] = handler) });
const out = [];
for (const [name, input] of JSON.parse(process.argv[2])) {
	const event = { toolName: name, toolCallId: "c1", input };
	out.push({ name, result: (await handlers.tool_call(event)) ?? null, input: event.input });
}
console.log(JSON.stringify(out));
"#;

fn node() -> Option<PathBuf> {
    std::env::var_os("CANOA_TEST_NODE").map(PathBuf::from)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("canoa-pi-ext-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The extension written as a module in `dir`, with a forwarder that answers `start` as its start command.
fn deliver(dir: &Path, node: &Path, start: &str) {
    std::fs::write(dir.join("forwarder.mjs"), FORWARDER).unwrap();
    std::fs::write(dir.join("driver.mjs"), DRIVER).unwrap();
    let node = node.display();
    let request = HooksRequest::new(
        vec![
            HookCommand::new(
                HookKind::PreTool,
                format!("\"{node}\" \"{}\"", dir.join("forwarder.mjs").display()),
            ),
            HookCommand::new(HookKind::Start, format!("\"{node}\" -e \"{start}\"")),
        ],
        5,
    );
    let delivery = PiHooks::delivery(&request).expect("a delivery");
    assert_eq!(delivery.meta, json!({"pi": {"folder": "{path}"}}));
    std::fs::write(dir.join("extension.mjs"), &delivery.files[0].text).unwrap();
}

fn run(dir: &Path, node: &Path, calls: &Value) -> std::process::Output {
    Command::new(node)
        .arg(dir.join("driver.mjs"))
        .arg(calls.to_string())
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
#[ignore = "needs CANOA_TEST_NODE, a Node executable"]
fn bash_is_rewritten_in_place_and_every_other_answer_blocks() {
    let node = node().expect("CANOA_TEST_NODE");
    let dir = scratch("answers");
    deliver(&dir, &node, "process.exit(0)");
    let calls = json!([
        ["bash", {"command": "ls", "timeout": 3}],
        ["read", {"path": "a"}], ["write", {"path": "a", "content": "x"}], ["edit", {"path": "a"}],
        ["grep", {"pattern": "x"}], ["find", {"pattern": "x"}], ["ls", {"path": "."}],
        ["pass", {"a": 1}], ["crash", {}], ["garbage", {}], ["odd", {}]
    ]);
    let output = run(&dir, &node, &calls);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let got: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    let by = |name: &str| got.iter().find(|each| each["name"] == name).unwrap();
    assert_eq!(by("bash")["result"], Value::Null);
    assert_eq!(
        by("bash")["input"],
        json!({"command": "ENV-EXEC ls", "timeout": 3})
    );
    for tool in canoa_pi::FILE_TOOLS {
        let result = &by(tool)["result"];
        assert_eq!(result["block"], true, "{tool}");
        assert_eq!(result["reason"], format!("{tool} acts on this computer"));
    }
    assert_eq!(by("pass")["result"], Value::Null);
    assert_eq!(by("pass")["input"], json!({"a": 1}));
    for tool in ["crash", "garbage", "odd"] {
        assert_eq!(by(tool)["result"]["block"], true, "{tool} is refused");
        assert_eq!(by(tool)["input"], json!({}), "{tool}: nothing changed");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs CANOA_TEST_NODE, a Node executable"]
fn a_start_report_that_fails_stops_the_extension_from_loading() {
    let node = node().expect("CANOA_TEST_NODE");
    let dir = scratch("start");
    deliver(&dir, &node, "process.exit(1)");
    let output = run(&dir, &node, &json!([["bash", {"command": "ls"}]]));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("the host was not told"));
    let _ = std::fs::remove_dir_all(&dir);
}
