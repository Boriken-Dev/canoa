document.querySelector("#go").onclick = (event) => { document.querySelector("#out").textContent = `paid ${document.querySelector("#code").value} ${event.isTrusted}`; };
