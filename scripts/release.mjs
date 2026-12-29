#!/usr/bin/env node
import { readFileSync, writeFileSync } from 'node:fs';
import { execSync } from 'node:child_process';
import { resolve } from 'node:path';

const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');
const version = args.find((a) => !a.startsWith('-'));

if (!version || !/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error('Usage: npm run release <version> [--dry-run]');
  console.error('Example: npm run release 0.1.20');
  console.error('Example: npm run release 0.1.20-beta.1');
  process.exit(1);
}

const root = process.cwd();
const pkgPath = resolve(root, 'package.json');
const tauriConfPath = resolve(root, 'src-tauri/tauri.conf.json');
const cargoPath = resolve(root, 'src-tauri/Cargo.toml');

const pkg = JSON.parse(readFileSync(pkgPath, 'utf8'));
pkg.version = version;

const tauriConf = JSON.parse(readFileSync(tauriConfPath, 'utf8'));
tauriConf.version = version;

let cargo = readFileSync(cargoPath, 'utf8');
const nextCargo = cargo.replace(/^version\s*=\s*"[^"]+"/m, `version = "${version}"`);
if (nextCargo === cargo && !cargo.includes(`version = "${version}"`)) {
  console.error('Failed to update version in src-tauri/Cargo.toml');
  process.exit(1);
}

const cargoLockPath = resolve(root, 'src-tauri/Cargo.lock');
let cargoLock = readFileSync(cargoLockPath, 'utf8');
const nextLock = cargoLock.replace(
  /(\[\[package\]\]\r?\nname = "(?:flowly|aura-music)"\r?\nversion = )"[^"]+"/,
  `$1"${version}"`
);

if (dryRun) {
  console.log(`[dry-run] Would bump version to ${version} and push tag v${version}`);
  process.exit(0);
}

writeFileSync(pkgPath, JSON.stringify(pkg, null, 2) + '\n', 'utf8');
writeFileSync(tauriConfPath, JSON.stringify(tauriConf, null, 2) + '\n', 'utf8');
writeFileSync(cargoPath, nextCargo, 'utf8');
if (nextLock !== cargoLock) {
  writeFileSync(cargoLockPath, nextLock, 'utf8');
}

const branch = execSync('git rev-parse --abbrev-ref HEAD', { encoding: 'utf8' }).trim() || 'main';
const run = (cmd) => execSync(cmd, { stdio: 'inherit' });
run('git add package.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json');
run(`git commit -m "chore: release v${version}"`);
run(`git tag -a v${version} -m "Release v${version}"`);
run(`git push origin ${branch} --follow-tags`);
