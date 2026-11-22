import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const desktop = fileURLToPath(new URL('../', import.meta.url));
const rune = new URL('../../experiments/rune-sentinel/', import.meta.url);
const staging = new URL('../build/rune-sentinel/', import.meta.url);
const args = process.argv.slice(2);
const config = ['--config', 'src-tauri/tauri.rust.conf.json'];
const targetOption = args.findIndex(arg => arg === '--target' || arg === '-t');
const requestedTarget = (targetOption < 0 ? undefined : args[targetOption + 1])
  ?? args.find(arg => arg.startsWith('--target='))?.slice('--target='.length);

function run(binary, arguments_, cwd = desktop, capture = false) {
  const result = spawnSync(binary, arguments_, {
    cwd,
    encoding: 'utf8',
    stdio: capture ? ['ignore', 'pipe', 'inherit'] : 'inherit',
  });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
  return result.stdout?.trim();
}

if (process.platform === 'darwin') {
  const target = requestedTarget ?? run('rustc', ['--print', 'host-tuple'], desktop, true);
  const macTargets = ['aarch64-apple-darwin', 'x86_64-apple-darwin'];
  const targets = target === 'universal-apple-darwin' ? macTargets : [target];
  if (!targets.every(arch => macTargets.includes(arch))) {
    throw new Error('Choose a macOS target for this desktop package.');
  }
  const toolchain = readFileSync(new URL('rust-toolchain.toml', rune), 'utf8')
    .match(/^channel\s*=\s*"([^"]+)"$/m)?.[1];
  if (!toolchain) throw new Error('The Rune toolchain pin is missing.');
  mkdirSync(staging, { recursive: true });
  const binaries = targets.map(arch => {
    run('cargo', [
      `+${toolchain}`, 'build', '--release', '--locked', '--target', arch,
      '--target-dir', fileURLToPath(new URL('target/', rune)),
    ], rune);
    const staged = new URL(`sentinel-rune-${arch}`, staging);
    copyFileSync(new URL(`target/${arch}/release/sentinel-rune`, rune), staged);
    return fileURLToPath(staged);
  });
  if (targets.length === 2) {
    const universal = fileURLToPath(new URL('sentinel-rune-universal-apple-darwin', staging));
    run('/usr/bin/lipo', ['-create', ...binaries, '-output', universal]);
    run('/usr/bin/codesign', ['--force', '--sign', '-', universal]);
  }
  config.push('--config', 'src-tauri/tauri.rune.conf.json');
}

run(process.execPath, ['scripts/stage-rust-engine.mjs', ...(requestedTarget ? [requestedTarget] : [])]);
run(process.execPath, ['node_modules/@tauri-apps/cli/tauri.js', 'build', ...config, ...args]);
