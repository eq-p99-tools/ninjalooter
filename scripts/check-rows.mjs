// Run from the repo root. Use a separate browser profile for the local fixture.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "vite";

const browser =
  process.env.CHROMIUM ||
  (process.platform === "win32"
    ? resolve(
        process.env["ProgramFiles(x86)"],
        "Microsoft/Edge/Application/msedge.exe",
      )
    : "chromium");
const dir = resolve("target/table-rows");
mkdirSync(dir, { recursive: true });
const bundle = await build({
  esbuild: { jsx: "automatic" },
  logLevel: "error",
  build: {
    write: false,
    cssCodeSplit: false,
    rollupOptions: {
      input: "scripts/table-rows.jsx",
      output: { format: "iife", inlineDynamicImports: true },
    },
  },
});
const js = bundle.output.find((o) => o.type === "chunk").code;
const css = bundle.output.find((o) => o.fileName.endsWith(".css")).source;
const page = resolve(dir, "index.html");
// Resize an actual viewport so media queries and viewport units participate.
const app =
  '<!doctype html><meta charset="utf-8"><style>' +
  css +
  `</style><div id="root"></div><script>
    window.onerror = msg => parent.document.querySelector("pre").textContent = msg;
    window.onunhandledrejection = e => window.onerror(String(e.reason));
  </script><script>` +
  js.replaceAll("</script", "<\\/script") +
  "</script>";
writeFileSync(
  page,
  `<!doctype html><meta charset="utf-8"><pre></pre><iframe></iframe><script>
 document.querySelector('iframe').srcdoc=${JSON.stringify(app).replaceAll("<", "\\u003c")};
</script>`,
);
const html = execFileSync(
  browser,
  [
    "--headless=new",
    "--disable-gpu",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-background-networking",
    "--user-data-dir=" + resolve(dir, "profile"),
    "--virtual-time-budget=8000",
    "--dump-dom",
    pathToFileURL(page).href,
  ],
  { encoding: "utf8", maxBuffer: 8 * 1024 * 1024, timeout: 45000 },
);
const result = html.match(/<pre>(.*?)<\/pre>/s)?.[1];
if (!result) throw Error("The layout fixture did not finish");
console.log(result);
if (!result.endsWith("PASS")) process.exitCode = 1;
