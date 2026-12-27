const said = document.querySelector("#said");
const say = (text) => { said.textContent = text; };
const at = (id) => document.getElementById(id);
if (location.search === "?frames") at("far").src = `http://localhost:${location.port}/frame.html?far`;
at("alert").onclick = () => { alert("Saved"); say("alert closed"); };
at("confirm").onclick = () => say(`confirm ${confirm("Remove it?")}`);
at("prompt").onclick = () => say(`prompt ${prompt("Your name?", "nobody")}`);
at("twice").ondblclick = (event) => say(`twice trusted ${event.isTrusted}`);
at("twice").oncontextmenu = (event) => { event.preventDefault(); say("right"); };
at("pointed").onclick = () => say("plain box");
at("item").onclick = () => say("menu item");
at("covered").onclick = () => say("covered clicked");
at("bottom").onclick = () => say("bottom");
at("late").onclick = () => say("late");
at("name").addEventListener("keydown", (event) => { if (event.ctrlKey && event.key === "k") { event.preventDefault(); say("chord"); } });
at("papers").onchange = (event) => say([...event.target.files].map((file) => `${file.name}:${file.size}`).join(","));
at("ask-file").onclick = () => {
  const field = document.createElement("input");
  field.type = "file";
  field.onchange = () => say(`asked ${field.files[0].name}`);
  field.click();
};
at("drag").ondragstart = (event) => event.dataTransfer.setData("text/plain", "parcel");
at("drop").ondragover = (event) => event.preventDefault();
at("drop").ondrop = (event) => { event.preventDefault(); say(`dropped ${event.dataTransfer.getData("text/plain")}`); };
at("knob").onpointerdown = (event) => { at("knob").setPointerCapture(event.pointerId); };
at("knob").onpointermove = (event) => { if (event.buttons === 1) at("knob").style.left = `${event.clientX - at("slider").getBoundingClientRect().left - 10}px`; };
customElements.define("shadow-part", class extends HTMLElement {
  connectedCallback() {
    const root = this.attachShadow({ mode: "open" });
    root.innerHTML = "<button>In the shadow</button>";
    root.querySelector("button").onclick = () => say("shadow");
  }
});
console.log("orders ready", { rows: 3 });
console.error("a bad row");
fetch("/data.json").then((reply) => reply.json());
fetch("/missing.json").catch(() => {});
