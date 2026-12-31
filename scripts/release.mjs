import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const version = process.argv[2];
if (!/^2\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version ?? "")) {
  console.error("Usage: npm run release -- 2.x.x");
  process.exit(2);
}

const files = [
  "package.json",
  "package-lock.json",
  "src-tauri/Cargo.toml",
  "src-tauri/Cargo.lock",
  "src-tauri/tauri.conf.json",
];

function git(...args) {
  return execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}

function runGit(...args) {
  execFileSync("git", args, { stdio: "inherit", env: { ...process.env, GIT_TERMINAL_PROMPT: "0" } });
}

function hasStagedChanges() {
  try {
    execFileSync("git", ["diff", "--cached", "--quiet"]);
    return false;
  } catch {
    return true;
  }
}

const branch = git("branch", "--show-current");
if (!branch) throw new Error("Release from a named branch, not a detached HEAD.");
if (hasStagedChanges()) {
  throw new Error("The index has staged changes. Commit or unstage them before releasing.");
}

const packageJson = JSON.parse(readFileSync("package.json", "utf8"));
const current = packageJson.version;
const [major, minor, patch] = version.split(".").map(Number);
const [currentMajor, currentMinor, currentPatch] = current.split(".").map(Number);
if (major !== 2 || [major, minor, patch].some((n) => !Number.isSafeInteger(n))) {
  throw new Error(`Invalid version: ${version}`);
}
if (
  version !== current &&
  (major < currentMajor || (major === currentMajor && minor < currentMinor) ||
    (major === currentMajor && minor === currentMinor && patch <= currentPatch))
) {
  throw new Error(`Version ${version} must be newer than the current version ${current}.`);
}

if (version !== current) {
  packageJson.version = version;
  writeFileSync("package.json", `${JSON.stringify(packageJson, null, 2)}\n`);

  const packageLock = JSON.parse(readFileSync("package-lock.json", "utf8"));
  packageLock.version = version;
  packageLock.packages[""].version = version;
  writeFileSync("package-lock.json", `${JSON.stringify(packageLock, null, 2)}\n`);

  const cargoToml = readFileSync("src-tauri/Cargo.toml", "utf8");
  const updatedCargoToml = cargoToml.replace(/^(version\s*=\s*)"[^"]+"/m, `$1"${version}"`);
  if (updatedCargoToml === cargoToml) throw new Error("Could not find the Cargo package version.");
  writeFileSync("src-tauri/Cargo.toml", updatedCargoToml);

  const tauriConfig = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
  tauriConfig.version = version;
  writeFileSync("src-tauri/tauri.conf.json", `${JSON.stringify(tauriConfig, null, 2)}\n`);

  const cargoLock = readFileSync("src-tauri/Cargo.lock", "utf8");
  const updatedCargoLock = cargoLock.replace(
    /(\[\[package\]\]\nname = "supreme-downloader"\nversion = )"[^"]+"/,
    `$1"${version}"`,
  );
  if (updatedCargoLock === cargoLock) throw new Error("Could not find the app package in Cargo.lock.");
  writeFileSync("src-tauri/Cargo.lock", updatedCargoLock);
}

const tag = `v${version}`;
const existingTag = (() => {
  try { return git("rev-parse", "-q", "--verify", `refs/tags/${tag}^{}`); }
  catch { return ""; }
})();

runGit("add", ...files);
if (hasStagedChanges()) {
  runGit("commit", "-m", `Release ${tag}`);
}

if (existingTag) {
  if (existingTag !== git("rev-parse", "HEAD")) {
    throw new Error(`Tag ${tag} already exists and points to a different commit.`);
  }
} else {
  runGit("tag", "-a", tag, "-m", `Supreme Downloader ${tag}`);
}

runGit("push", "origin", `HEAD:refs/heads/${branch}`);
runGit("push", "origin", `refs/tags/${tag}`);
console.log(`Published ${tag}. GitHub Actions is building the release now.`);
