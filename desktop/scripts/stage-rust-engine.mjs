import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const target = new URL('../../rust-version/target/', import.meta.url);
const manifest = fileURLToPath(new URL('../../rust-version/Cargo.toml', import.meta.url));
const triple = process.argv[2];
const universal = triple === 'universal-apple-darwin';
const targets = universal ? ['aarch64-apple-darwin', 'x86_64-apple-darwin'] : [triple];

function run(binary, args) {
  const result = spawnSync(binary, args, { stdio: 'inherit' });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

const windows = triple ? triple.includes('-windows-') : process.platform === 'win32';
const name = windows ? 'driftguard-rust.exe' : 'driftguard-rust';
const binaries = targets.map(arch => {
  run('cargo', [
    'build', '--locked', '--release', '--manifest-path', manifest,
    '--target-dir', fileURLToPath(target), ...(arch ? ['--target', arch] : []),
  ]);
  return fileURLToPath(new URL(arch ? `${arch}/release/${name}` : `release/${name}`, target));
});

const directory = new URL('../build/rust-engine/', import.meta.url);
mkdirSync(directory, { recursive: true });
const destination = fileURLToPath(new URL(name, directory));
if (universal) {
  run('/usr/bin/lipo', ['-create', ...binaries, '-output', destination]);
  run('/usr/bin/codesign', ['--force', '--sign', '-', destination]);
} else {
  copyFileSync(binaries[0], destination);
}
