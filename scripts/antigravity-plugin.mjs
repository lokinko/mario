#!/usr/bin/env node
// Build, validate, and install the self-contained Mario Antigravity plugin bundle.
import { spawnSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, rmSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cargoTargetDir, root } from './server-artifacts.mjs';

const EXE_SUFFIX = process.platform === 'win32' ? '.exe' : '';
const DEFAULT_BUNDLE_DIR = resolve(root, 'outputs/antigravity-plugin');
const PLUGIN_SOURCE_DIR = resolve(root, 'plugin');

function isFile(filePath) {
  try {
    return statSync(filePath).isFile();
  } catch {
    return false;
  }
}

export function findAgyBinary(env = process.env) {
  const explicit = env.MARIO_ANTIGRAVITY_BIN?.trim();
  if (explicit && isFile(explicit)) return explicit;

  const binName = `agy${EXE_SUFFIX}`;
  const pathEnv = env.PATH || '';
  const sep = process.platform === 'win32' ? ';' : ':';
  for (const segment of pathEnv.split(sep)) {
    if (!segment) continue;
    const candidate = join(segment, binName);
    if (isFile(candidate)) return candidate;
  }

  const localBin = join(homedir(), '.local', 'bin', binName);
  if (isFile(localBin)) return localBin;
  if (process.platform !== 'win32') {
    for (const fallback of ['/opt/homebrew/bin/agy', '/usr/local/bin/agy']) {
      if (isFile(fallback)) return fallback;
    }
  }
  return null;
}

function runChecked(command, args, { cwd = root, env = process.env } = {}) {
  const result = spawnSync(command, args, {
    cwd,
    env,
    stdio: 'inherit',
    windowsHide: true,
  });
  if (result.error) {
    throw new Error(`无法执行 ${command}：${result.error.message}`);
  }
  if (result.status !== 0) {
    throw new Error(`${command} ${args.join(' ')} 失败（退出码 ${result.status}）`);
  }
}

export function parseCliArgs(argv) {
  const [command = 'help', ...rest] = argv;
  const options = {
    command,
    bundleDir: DEFAULT_BUNDLE_DIR,
    bundle: false,
    dryRun: false,
    skipBuild: false,
    debug: false,
    target: null,
  };
  for (let i = 0; i < rest.length; i++) {
    const arg = rest[i];
    if (arg === '--bundle') {
      options.bundle = true;
    } else if (arg === '--bundle-dir') {
      const value = rest[++i];
      if (!value || value.startsWith('--')) throw new Error('--bundle-dir 需要目录路径');
      options.bundleDir = resolve(value);
    } else if (arg === '--dry-run') {
      options.dryRun = true;
    } else if (arg === '--skip-build') {
      options.skipBuild = true;
    } else if (arg === '--debug') {
      options.debug = true;
    } else if (arg === '--help' || arg === '-h') {
      options.command = 'help';
    } else if (!arg.startsWith('--') && !options.target) {
      options.target = resolve(arg);
    } else {
      throw new Error(`未知参数：${arg}`);
    }
  }
  return options;
}

export function validatePlugin(targetDir, { strict = true, env = process.env } = {}) {
  const agy = findAgyBinary(env);
  if (!agy) {
    throw new Error('未检测到本机 Antigravity CLI（agy），无法执行插件校验。');
  }
  const args = ['plugin', 'validate', ...(strict ? ['--strict'] : []), targetDir];
  runChecked(agy, args, { env });
}

export function buildPlugin({
  bundleDir = DEFAULT_BUNDLE_DIR,
  skipBuild = false,
  debug = false,
  env = process.env,
} = {}) {
  const targetDir = cargoTargetDir(env);
  const profile = debug ? 'debug' : 'release';
  const serverBin = join(targetDir, profile, `mario-server${EXE_SUFFIX}`);
  const clientDist = resolve(root, 'client/dist');

  if (!skipBuild) {
    const npmCmd = process.platform === 'win32' ? 'npm.cmd' : 'npm';
    runChecked(npmCmd, ['run', 'build', '--prefix', 'client'], { env });
    const cargoArgs = ['build', '--manifest-path', 'server/Cargo.toml'];
    if (!debug) cargoArgs.push('--release');
    runChecked('cargo', cargoArgs, { env: { ...env, CARGO_TARGET_DIR: targetDir } });
  }

  if (!isFile(serverBin)) {
    throw new Error(`未找到编译产物 mario-server：${serverBin}`);
  }
  if (!isFile(join(clientDist, 'index.html'))) {
    throw new Error(`未找到前端构建产物：${join(clientDist, 'index.html')}`);
  }

  rmSync(bundleDir, { recursive: true, force: true });
  mkdirSync(bundleDir, { recursive: true });
  cpSync(PLUGIN_SOURCE_DIR, bundleDir, { recursive: true });

  const bundledServer = join(bundleDir, 'bin', `mario-server${EXE_SUFFIX}`);
  cpSync(serverBin, bundledServer);
  cpSync(clientDist, join(bundleDir, 'web'), { recursive: true });

  if (process.platform !== 'win32') {
    chmodSync(join(bundleDir, 'bin', 'mario-mcp'), 0o755);
    chmodSync(bundledServer, 0o755);
  }

  const agy = findAgyBinary(env);
  if (agy) {
    runChecked(agy, ['plugin', 'validate', '--strict', bundleDir], { env });
  } else {
    console.log('提示：未检测到 agy CLI，已跳过构建后 strict 校验。');
  }
  console.log(`Antigravity 插件已构建至：${bundleDir}`);
  return bundleDir;
}

export function installPlugin({
  bundleDir = DEFAULT_BUNDLE_DIR,
  dryRun = false,
  skipBuild = false,
  debug = false,
  env = process.env,
} = {}) {
  if (!dryRun) {
    buildPlugin({ bundleDir, skipBuild, debug, env });
  } else if (!skipBuild && existsSync(bundleDir)) {
    const agy = findAgyBinary(env);
    if (agy) runChecked(agy, ['plugin', 'validate', '--strict', bundleDir], { env });
  }

  const agy = findAgyBinary(env);
  if (dryRun) {
    const commandPreview = `${agy || 'agy'} plugin install ${bundleDir}`;
    console.log(`[dry-run] ${commandPreview}`);
    return { dryRun: true, bundleDir, command: commandPreview };
  }

  if (!agy) {
    throw new Error('未检测到本机 Antigravity CLI（agy），无法安装插件。');
  }
  runChecked(agy, ['plugin', 'install', bundleDir], { env });
  console.log(`已安装 Mario Antigravity 插件：${bundleDir}`);
  return { dryRun: false, bundleDir };
}

function printHelp() {
  console.log(`用法: node scripts/antigravity-plugin.mjs <build|validate|install> [options]

命令:
  build      构建前端与 mario-server，组装到 outputs/antigravity-plugin 并运行严格校验
  validate   使用 agy plugin validate --strict 校验插件目录（默认 plugin/，加 --bundle 校验构建产物）
  install    先 build 再调用 agy plugin install 安装插件

选项:
  --bundle            validate 时改为校验 outputs/antigravity-plugin
  --bundle-dir <dir>  自定义插件打包目录（默认 outputs/antigravity-plugin）
  --dry-run           install 时仅输出将执行的安装命令，不修改 ~/.gemini/config/plugins
  --skip-build        跳过前端与 Rust 编译，直接复用已有产物
  --debug             构建 debug 版 mario-server
`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const options = parseCliArgs(process.argv.slice(2));
  if (options.command === 'build') {
    buildPlugin(options);
  } else if (options.command === 'validate') {
    const target = options.target || (options.bundle ? options.bundleDir : PLUGIN_SOURCE_DIR);
    validatePlugin(target);
  } else if (options.command === 'install') {
    installPlugin(options);
  } else {
    printHelp();
  }
}
