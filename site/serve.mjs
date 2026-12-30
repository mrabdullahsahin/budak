// Serves site/dist under /budak/, as GitHub Pages does.
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";

const dist = join(import.meta.dirname, "dist");
const types = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".webp": "image/webp", ".png": "image/png", ".mp3": "audio/mpeg", ".woff2": "font/woff2", ".txt": "text/plain", ".xml": "application/xml" };

createServer((request, response) => {
  const path = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
  if (!path.startsWith("/budak/")) return response.writeHead(302, { location: "/budak/" }).end();
  let file = join(dist, normalize(path.slice("/budak".length)));
  if (existsSync(file) && statSync(file).isDirectory()) file = join(file, "index.html");
  const found = file.startsWith(dist) && existsSync(file);
  if (!found) file = join(dist, "404.html");
  response.writeHead(found ? 200 : 404, { "content-type": `${types[extname(file)] ?? "application/octet-stream"}; charset=utf-8` });
  createReadStream(file).pipe(response);
}).listen(4000, "127.0.0.1", () => console.log("http://localhost:4000/budak/"));
