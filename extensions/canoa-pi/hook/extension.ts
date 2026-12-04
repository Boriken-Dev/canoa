// @ts-nocheck
// The extension Canoa gives Pi so that its own tools act in an environment, loaded with `-e` after the permission gate. Every tool
// call, once the gate has allowed it, is put to the host's forwarder, which answers one of: nothing (the tool passes as it is), a
// rewrite (`bash` runs the command that carries the work to the environment) or a refusal (`read`, `write`, `edit`, `grep`, `find`
// and `ls` search this computer, so they never run: the model is told to use `bash`). The extension runs no file tool itself.
//
// It fails closed: a forwarder that cannot be started, that exits with a status but 0, that is silent past its deadline, or that
// answers anything but one of the three refuses the call, and a forwarder that cannot be reached when Pi starts makes Pi exit.
// `__TOOL__`, `__START__` and `__SECONDS__` stand for the forwarder's two command lines (JSON strings) and its time limit.
import { spawn, spawnSync } from "node:child_process";

const TOOL = __TOOL__;
const START = __START__;
const SECONDS = __SECONDS__;
const LIMIT = 64 * 1024 * 1024;

// The host is told the session started with this extension in force; its prompts are refused until it is.
{
	const started = spawnSync(START, { shell: true, input: "{}", timeout: (SECONDS + 5) * 1000, windowsHide: true });
	if (started.error || started.status !== 0) {
		throw new Error("the host was not told the session started: " + (started.error?.message ?? "exit " + started.status));
	}
}

// The forwarder's answer to one call as text; any failure throws.
function ask(payload) {
	return new Promise((resolve, reject) => {
		const child = spawn(TOOL, { shell: true, windowsHide: true });
		let out = "";
		let err = "";
		let settled = false;
		const finish = (error, value) => {
			if (settled) return;
			settled = true;
			clearTimeout(timer);
			if (error) {
				try {
					child.kill();
				} catch (ignored) {
					// Already gone.
				}
				reject(error);
			} else resolve(value);
		};
		const timer = setTimeout(() => finish(new Error("the host did not answer in time")), (SECONDS + 5) * 1000);
		child.stdout.setEncoding("utf8");
		child.stderr.setEncoding("utf8");
		child.stdout.on("data", (text) => {
			out += text;
			if (out.length > LIMIT) finish(new Error("the host's answer is too long"));
		});
		child.stderr.on("data", (text) => {
			if (err.length < 4096) err += text;
		});
		child.on("error", (error) => finish(error));
		child.on("close", (code) => {
			if (code === 0) finish(undefined, out);
			else finish(new Error(err.trim() || "the forwarder exited with " + code));
		});
		child.stdin.on("error", () => {});
		child.stdin.end(JSON.stringify(payload));
	});
}

export default function (pi) {
	pi.on("tool_call", async (event) => {
		try {
			const text = await ask({
				tool_name: event.toolName,
				tool_input: event.input ?? {},
				tool_use_id: event.toolCallId ?? null,
				cwd: process.cwd(),
			});
			if (text.trim() === "") return undefined;
			const answer = JSON.parse(text);
			if (answer?.decision === "rewrite" && answer.input !== null && typeof answer.input === "object" && !Array.isArray(answer.input)) {
				// What Pi runs is the object it holds: its keys are replaced in place.
				for (const key of Object.keys(event.input)) delete event.input[key];
				Object.assign(event.input, answer.input);
				return undefined;
			}
			if (answer?.decision === "deny" && typeof answer.reason === "string") {
				return { block: true, reason: answer.reason };
			}
			return { block: true, reason: "The host's answer for this tool was not one this extension takes; nothing ran." };
		} catch (error) {
			return { block: true, reason: "The host did not answer for this tool (" + (error?.message ?? error) + "); nothing ran on this computer." };
		}
	});
}
