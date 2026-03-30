const express = require("express");
const net = require("net");
const path = require("path");

const app = express();
const PORT = process.env.PORT || 9800;

// Parse BAZZCTL_SERVICES env: "name|image|port,name|image|port,..."
const SERVICES = (process.env.BAZZCTL_SERVICES || "")
  .split(",")
  .filter(Boolean)
  .map((entry) => {
    const [name, image, port] = entry.split("|");
    return { name, image, port: port ? parseInt(port, 10) : null };
  });

app.use(express.static(path.join(__dirname, "public")));

// Probe a TCP port to check if a service is reachable
function probePort(port, timeout = 2000) {
  return new Promise((resolve) => {
    if (!port) return resolve(false);
    const sock = new net.Socket();
    sock.setTimeout(timeout);
    sock.once("connect", () => {
      sock.destroy();
      resolve(true);
    });
    sock.once("timeout", () => {
      sock.destroy();
      resolve(false);
    });
    sock.once("error", () => {
      sock.destroy();
      resolve(false);
    });
    sock.connect(port, "host.docker.internal");
  });
}

// API: return service list with live reachability status
app.get("/api/services", async (_req, res) => {
  const results = await Promise.all(
    SERVICES.map(async (svc) => {
      const reachable = await probePort(svc.port);
      return {
        name: svc.name,
        image: svc.image,
        port: svc.port,
        status: reachable ? "running" : "unreachable",
      };
    })
  );
  res.json({ services: results });
});

app.listen(PORT, "0.0.0.0", () => {
  console.log(`bazzctl dashboard running on port ${PORT}`);
  console.log(`Monitoring ${SERVICES.length} services`);
});
