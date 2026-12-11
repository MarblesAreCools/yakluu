// node --test scripts/
import { test } from "node:test";
import assert from "node:assert/strict";
import { buildLatest } from "./latest-json.mjs";

const REPO = "owner/app";
const base = () => ({
  files: ["YaKluu.app.tar.gz", "YaKluu.app.tar.gz.sig", "YaKluu_0.2.0_x64-setup.exe", "YaKluu_0.2.0_x64-setup.exe.sig", "YaKluu_0.2.0_universal.dmg"],
  sigs: { "YaKluu.app.tar.gz.sig": "MAC-SIG", "YaKluu_0.2.0_x64-setup.exe.sig": "WIN-SIG" },
  tag: "v0.2.0",
  version: "0.2.0",
  repo: REPO,
  notes: "",
});

test("builds_all_three_platforms", () => {
  const j = buildLatest(base());
  assert.equal(j.version, "0.2.0");
  const mac = `https://github.com/${REPO}/releases/download/v0.2.0/YaKluu.app.tar.gz`;
  assert.equal(j.platforms["darwin-aarch64"].url, mac);
  assert.equal(j.platforms["darwin-x86_64"].url, mac);
  assert.equal(j.platforms["darwin-aarch64"].signature, "MAC-SIG");
  assert.match(j.platforms["windows-x86_64"].url, /_x64-setup\.exe$/);
  assert.equal(j.platforms["windows-x86_64"].signature, "WIN-SIG");
  assert.ok(!Number.isNaN(Date.parse(j.pub_date)));
});

test("missing_platform_fails", () => {
  const b = base();
  b.files = b.files.filter((f) => !f.includes(".exe"));
  assert.throws(() => buildLatest(b), /windows/i);
  const c = base();
  c.files = c.files.filter((f) => !f.includes(".tar.gz"));
  assert.throws(() => buildLatest(c), /mac/i);
});

test("missing_signature_fails", () => {
  const b = base();
  delete b.sigs["YaKluu.app.tar.gz.sig"];
  assert.throws(() => buildLatest(b), /signature/i);
});

test("tag_must_match_version", () => {
  assert.throws(() => buildLatest({ ...base(), tag: "v0.3.0" }), /version/i);
});

test("names_with_spaces_are_encoded", () => {
  const b = base();
  b.files = ["Ya Kluu.app.tar.gz", "Ya Kluu.app.tar.gz.sig", "YaKluu_0.2.0_x64-setup.exe", "YaKluu_0.2.0_x64-setup.exe.sig"];
  b.sigs = { "Ya Kluu.app.tar.gz.sig": "M", "YaKluu_0.2.0_x64-setup.exe.sig": "W" };
  assert.match(buildLatest(b).platforms["darwin-x86_64"].url, /Ya%20Kluu\.app\.tar\.gz$/);
});
