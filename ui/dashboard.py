"""bazzctl dashboard — single-file HTTP server with embedded UI."""

import http.server
import json
import os
import socket

PORT = int(os.environ.get("PORT", "9800"))

# Parse BAZZCTL_SERVICES env: "name|image|port,name|image|port,..."
SERVICES = []
for entry in os.environ.get("BAZZCTL_SERVICES", "").split(","):
    parts = entry.strip().split("|")
    if len(parts) >= 3:
        SERVICES.append({"name": parts[0], "image": parts[1], "port": int(parts[2])})


def probe_port(port, host="10.0.2.2", timeout=2):
    """Check if a TCP port is reachable. 10.0.2.2 is the QEMU host gateway."""
    try:
        with socket.create_connection((host, port), timeout=timeout):
            return True
    except (OSError, socket.timeout):
        return False


HTML = r"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>bazzctl dashboard</title>
  <style>
    :root {
      --bg: #0d1117; --surface: #161b22; --border: #30363d;
      --text: #e6edf3; --text-dim: #8b949e; --accent: #58a6ff;
      --green: #3fb950; --red: #f85149;
    }
    * { margin: 0; padding: 0; box-sizing: border-box; }
    body { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; background: var(--bg); color: var(--text); min-height: 100vh; }
    header { border-bottom: 1px solid var(--border); padding: 16px 24px; display: flex; align-items: center; gap: 12px; }
    header h1 { font-size: 18px; font-weight: 600; }
    header h1 span { color: var(--text-dim); font-weight: 400; }
    .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--green); animation: pulse 2s infinite; }
    @keyframes pulse { 0%,100%{opacity:1} 50%{opacity:0.4} }
    .toolbar { padding: 12px 24px; display: flex; align-items: center; justify-content: space-between; border-bottom: 1px solid var(--border); font-size: 13px; color: var(--text-dim); }
    main { padding: 24px; }
    .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 16px; }
    .card { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 16px; transition: border-color 0.15s; }
    .card:hover { border-color: var(--accent); }
    .card-header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px; }
    .card-name { font-size: 15px; font-weight: 600; display: flex; align-items: center; gap: 8px; }
    .badge { font-size: 11px; padding: 2px 8px; border-radius: 12px; font-weight: 500; text-transform: uppercase; letter-spacing: 0.5px; }
    .badge-running { background: rgba(63,185,80,0.15); color: var(--green); }
    .badge-unreachable { background: rgba(248,81,73,0.15); color: var(--red); }
    .card-details { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; font-size: 13px; }
    .detail { display: flex; flex-direction: column; gap: 2px; }
    .detail-label { color: var(--text-dim); font-size: 11px; text-transform: uppercase; letter-spacing: 0.5px; }
    .detail-value { font-family: 'SF Mono','Fira Code',monospace; font-size: 13px; }
    .empty { text-align: center; padding: 80px 24px; color: var(--text-dim); }
    .empty h2 { font-size: 16px; margin-bottom: 8px; color: var(--text); }
    .summary { padding: 16px 24px; border-top: 1px solid var(--border); font-size: 13px; color: var(--text-dim); display: flex; gap: 24px; position: fixed; bottom: 0; left: 0; right: 0; background: var(--surface); }
    .summary strong { color: var(--text); }
  </style>
</head>
<body>
<header><div class="dot" id="dot"></div><h1>bazzctl <span>dashboard</span></h1></header>
<div class="toolbar"><div id="count"></div><div id="updated"></div></div>
<main><div id="content"></div></main>
<div class="summary" id="summary"></div>
<script>
  const ICONS={"postgres":"\u{1F418}","redis":"\u{1F534}","nginx":"\u{1F310}","python":"\u{1F40D}","node":"\u{1F7E2}","grafana":"\u{1F4CA}","mongo":"\u{1F343}","mysql":"\u{1F42C}","mariadb":"\u{1F42C}","rabbitmq":"\u{1F407}"};
  function icon(img){for(const[k,v]of Object.entries(ICONS))if((img||"").toLowerCase().includes(k))return v;return"\u{1F4E6}";}
  function badge(s){return`<span class="badge badge-${s}">${s}</span>`;}
  function card(s){return`<div class="card"><div class="card-header"><div class="card-name"><span>${icon(s.image)}</span>${s.name}</div>${badge(s.status)}</div><div class="card-details"><div class="detail"><span class="detail-label">Image</span><span class="detail-value">${s.image}</span></div><div class="detail"><span class="detail-label">Port</span><span class="detail-value">${s.port||"none"}</span></div></div></div>`;}
  async function refresh(){try{const r=await fetch("/api/services"),d=await r.json(),svcs=d.services||[];const el=document.getElementById("content"),dot=document.getElementById("dot"),cnt=document.getElementById("count"),upd=document.getElementById("updated"),sum=document.getElementById("summary");if(!svcs.length){el.innerHTML=`<div class="empty"><h2>No services</h2></div>`;dot.style.background="var(--text-dim)";cnt.textContent="";sum.innerHTML="";}else{el.innerHTML=`<div class="grid">${svcs.map(card).join("")}</div>`;const run=svcs.filter(s=>s.status==="running").length,tot=svcs.length;dot.style.background=run===tot?"var(--green)":"var(--red)";cnt.textContent=`${tot} service${tot!==1?"s":""}`;sum.innerHTML=`<span><strong>${run}</strong> running</span><span><strong>${tot-run}</strong> unreachable</span><span><strong>${tot}</strong> total</span>`;}upd.textContent=`Updated ${new Date().toLocaleTimeString()}`;}catch(e){document.getElementById("dot").style.background="var(--red)";document.getElementById("updated").textContent="Connection error";}}
  refresh();setInterval(refresh,3000);
</script>
</body></html>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/api/services":
            results = []
            for svc in SERVICES:
                reachable = probe_port(svc["port"])
                results.append({**svc, "status": "running" if reachable else "unreachable"})
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps({"services": results}).encode())
        else:
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(HTML.encode())

    def log_message(self, format, *args):
        pass  # silence request logs


if __name__ == "__main__":
    print(f"bazzctl dashboard on port {PORT}, monitoring {len(SERVICES)} services")
    http.server.HTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
