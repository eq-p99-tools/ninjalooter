// Render the real app at Qt's client size in disposable Chromium profiles.
import { execFile } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { build } from "vite";

const browser =
  process.env.CHROMIUM ||
  (process.platform === "win32"
    ? resolve(
        process.env["ProgramFiles(x86)"],
        "Microsoft/Edge/Application/msedge.exe",
      )
    : "chromium");
const dir = resolve(process.argv[2]);
const cases = JSON.parse(readFileSync(resolve(dir, "cases.json"), "utf8"));
const bundle = await build({
  esbuild: { jsx: "automatic" },
  logLevel: "error",
  build: {
    write: false,
    cssCodeSplit: false,
    rollupOptions: {
      input: "scripts/parity/screens.jsx",
      output: { format: "iife", inlineDynamicImports: true },
    },
  },
});
const js = bundle.output.find((o) => o.type === "chunk").code;
const css = bundle.output.find((o) => o.fileName.endsWith(".css")).source;
writeFileSync(resolve(dir, "app.js"), js);
writeFileSync(resolve(dir, "app.css"), css);
const run = promisify(execFile);

async function worker(index) {
  while (cases.length) {
    const { key, size, ...fixture } = cases.shift();
    const page = resolve(dir, key + ".html");
    const html =
      '<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="app.css">' +
      '<div id="root"></div><script>window.fixture=' +
      JSON.stringify(fixture).replaceAll("<", "\\u003c") +
      '</script><script src="app.js"></script>';
    // Headless Edge measures its initial layout with a minimum window
    // width and browser chrome. Match Qt client bounds even for small dialogs.
    const outer =
      "<!doctype html><style>body{margin:0}iframe{border:0;display:block}</style>" +
      '<iframe width="' +
      size[0] +
      '" height="' +
      size[1] +
      '"></iframe>' +
      '<script>document.querySelector("iframe").srcdoc=' +
      JSON.stringify(html).replaceAll("<", "\\u003c") +
      "</script>";
    writeFileSync(page, outer);
    const args = [
      "--headless=new",
      "--disable-gpu",
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-background-networking",
      "--force-device-scale-factor=1",
      "--user-data-dir=" + resolve(dir, "browser-" + index),
      "--virtual-time-budget=6500",
      "--window-size=" + size.join(","),
      "--dump-dom",
      "--screenshot=" + resolve(dir, key + ".png"),
      pathToFileURL(page).href,
    ];
    const { stdout } = await run(browser, args, {
      timeout: 30000,
      maxBuffer: 4 * 1024 * 1024,
    });
    const raw = stdout.match(/<pre id="report"[^>]*>(.*?)<\/pre>/s);
    if (!raw)
      throw Error("Missing DOM report for " + key + ": " + stdout.slice(-300));
    const result = JSON.parse(
      raw[1]
        .replaceAll("&lt;", "<")
        .replaceAll("&gt;", ">")
        .replaceAll("&amp;", "&"),
    );
    writeFileSync(resolve(dir, key + ".json"), JSON.stringify(result));
    if (result.error) console.error(key, result.error);
  }
}
await Promise.all([worker(0), worker(1), worker(2)]);
