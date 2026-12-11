// Builds latest.json, the file the app's updater reads, from a release's files.
//   node scripts/latest-json.mjs <dir with the release files> <tag> <owner/repo>
// The Mac build is universal, so both Mac kinds get the same file; Windows gets
// the -setup.exe installer. Fails if anything is missing, so a release never
// leaves one computer without its update.
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export function buildLatest({ files, sigs, tag, version, repo, notes = "" }) {
  if (tag !== `v${version}`) throw new Error(`Tag ${tag} doesn't match the app's version ${version}.`);
  const pick = (what, test) => {
    const f = files.find((n) => test(n) && !n.endsWith(".sig"));
    if (!f) throw new Error(`No ${what} update file in the release.`);
    const sig = sigs[`${f}.sig`];
    if (!sig) throw new Error(`No signature for ${f}.`);
    return { signature: sig.trim(), url: `https://github.com/${repo}/releases/download/${tag}/${encodeURIComponent(f)}` };
  };
  const mac = pick("Mac", (n) => n.endsWith(".app.tar.gz"));
  const win = pick("Windows", (n) => n.endsWith("-setup.exe"));
  return {
    version,
    notes,
    pub_date: new Date().toISOString(),
    platforms: { "darwin-aarch64": mac, "darwin-x86_64": mac, "windows-x86_64": win },
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [dir, tag, repo] = process.argv.slice(2);
  if (!dir || !tag || !repo) throw new Error("usage: latest-json.mjs <dir> <tag> <owner/repo>");
  const conf = new URL("../src-tauri/tauri.conf.json", import.meta.url);
  const { version } = JSON.parse(readFileSync(conf, "utf8"));
  const files = readdirSync(dir);
  const sigs = Object.fromEntries(files.filter((f) => f.endsWith(".sig")).map((f) => [f, readFileSync(join(dir, f), "utf8")]));
  const out = buildLatest({ files, sigs, tag, version, repo });
  writeFileSync(join(dir, "latest.json"), JSON.stringify(out, null, 2) + "\n");
  console.log(`latest.json for ${version}`);
}
