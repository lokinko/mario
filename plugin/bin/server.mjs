#!/usr/bin/env node
// Zero-dependency MCP stdio server for the Mario Antigravity plugin.
// Never writes logs to stdout (reserved strictly for JSON-RPC 2.0 messages).
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import {
  chmodSync,
  closeSync,
  existsSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { createServer } from 'node:net';
import { homedir, tmpdir } from 'node:os';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const PLUGIN_VERSION = '0.6.0';
const DEFAULT_PORT = 4217;
const PG_USER = 'mario_plugin';
const PG_DB = 'mario_plugin';
const EXE_SUFFIX = process.platform === 'win32' ? '.exe' : '';
const BIN_DIR = dirname(fileURLToPath(import.meta.url));
const PLUGIN_ROOT = resolve(process.env.PLUGIN_ROOT?.trim() || resolve(BIN_DIR, '..'));

export const TOOL_DEFINITIONS = [
  {
    name: 'open_mario',
    description:
      '启动或复用本地 Mario 个人投资分析工作台及 PostgreSQL 数据库，默认注入本机 Antigravity 原生模型通道并可自动在浏览器中打开工作台。',
    inputSchema: {
      type: 'object',
      additionalProperties: false,
      properties: {
        openBrowser: {
          type: 'boolean',
          default: true,
          description: '启动或复用服务后是否在系统默认浏览器打开 Mario 工作台（默认 true）。',
        },
        port: {
          type: 'integer',
          minimum: 1,
          maximum: 65535,
          description: '首选本地监听端口（默认 4217；若已被占用则自动选择空闲端口）。',
        },
      },
    },
  },
  {
    name: 'mario_status',
    description:
      '查询本地 Mario 服务、PostgreSQL 数据库、数据持久化目录以及本机 Antigravity CLI（agy）模型可用状态。',
    inputSchema: {
      type: 'object',
      additionalProperties: false,
      properties: {},
    },
  },
  {
    name: 'list_antigravity_models',
    description: '调用本机 Antigravity CLI（agy models）并返回结构化的可用原生模型清单与默认模型。',
    inputSchema: {
      type: 'object',
      additionalProperties: false,
      properties: {},
    },
  },
  {
    name: 'stop_mario',
    description: '优雅停止由 Mario 插件启动的本地 mario-server 与 PostgreSQL 实例，并清理运行态文件。',
    inputSchema: {
      type: 'object',
      additionalProperties: false,
      properties: {},
    },
  },
];

function dataDirectory() {
  const dir = resolve(process.env.PLUGIN_DATA?.trim() || join(homedir(), '.mario-plugin'));
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  if (process.platform !== 'win32') {
    try {
      chmodSync(dir, 0o700);
    } catch {
      /* ignore best-effort chmod failures */
    }
  }
  return dir;
}

function readOrCreateSecret(dir, filename, factory) {
  const file = join(dir, filename);
  if (!existsSync(file)) {
    const tmp = `${file}.${randomBytes(6).toString('hex')}.tmp`;
    writeFileSync(tmp, factory(), { mode: 0o600, flag: 'wx' });
    renameSync(tmp, file);
  }
  if (process.platform !== 'win32') {
    try {
      chmodSync(file, 0o600);
    } catch {
      /* ignore */
    }
  }
  return readFileSync(file, 'utf8').trim();
}

function runtimeFile(dir) {
  return join(dir, 'runtime.json');
}

function readRuntime(dir) {
  const file = runtimeFile(dir);
  if (!existsSync(file)) return null;
  try {
    return JSON.parse(readFileSync(file, 'utf8'));
  } catch {
    return null;
  }
}

function writeRuntime(dir, state) {
  const file = runtimeFile(dir);
  const tmp = `${file}.${randomBytes(6).toString('hex')}.tmp`;
  writeFileSync(tmp, JSON.stringify(state, null, 2) + '\n', { mode: 0o600 });
  renameSync(tmp, file);
}

function removeRuntime(dir) {
  try {
    rmSync(runtimeFile(dir), { force: true });
  } catch {
    /* ignore */
  }
}

function isFile(filePath) {
  try {
    return statSync(filePath).isFile();
  } catch {
    return false;
  }
}

function isProcessAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error?.code === 'EPERM';
  }
}

function findInPath(name) {
  const pathEnv = process.env.PATH || '';
  const sep = process.platform === 'win32' ? ';' : ':';
  for (const segment of pathEnv.split(sep)) {
    if (!segment) continue;
    const candidate = join(segment, name);
    if (isFile(candidate)) return candidate;
  }
  return null;
}

export function resolveAgyBinary() {
  const explicit = process.env.MARIO_ANTIGRAVITY_BIN?.trim();
  if (explicit) {
    if (explicit.includes('/') || explicit.includes('\\') || isAbsolute(explicit)) {
      return isFile(explicit) ? explicit : null;
    }
    const found = findInPath(explicit);
    if (found) return found;
  }
  const binaryName = `agy${EXE_SUFFIX}`;
  const inPath = findInPath(binaryName);
  if (inPath) return inPath;
  const localBin = join(homedir(), '.local', 'bin', binaryName);
  if (isFile(localBin)) return localBin;
  if (process.platform !== 'win32') {
    for (const fallback of ['/opt/homebrew/bin/agy', '/usr/local/bin/agy']) {
      if (isFile(fallback)) return fallback;
    }
  }
  return null;
}

export function stripAnsi(input) {
  return String(input ?? '')
    .replace(/\u001b\[[0-9;?]*[ -/]*[@-~]/g, '')
    .replace(/\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)/g, '')
    .replace(/\u001b[@-Z\\-_]/g, '');
}

const SKIP_MODEL_TOKENS = new Set([
  'model',
  'models',
  'id',
  'name',
  'warning:',
  'error:',
  'usage:',
  'fetching',
]);

export function parseAgyModelsOutput(raw, defaultHint = process.env.MARIO_ANTIGRAVITY_DEFAULT_MODEL) {
  const cleaned = stripAnsi(raw);
  const seen = new Set();
  const models = [];

  for (const rawLine of cleaned.split('\n')) {
    const frames = rawLine
      .split('\r')
      .map((segment) => segment.trim())
      .filter(Boolean);
    if (frames.length === 0) continue;
    const line = frames[frames.length - 1];
    const match = line.match(/^(\S+)\s+(.+)$/);
    if (!match) continue;
    const [, modelId, displayRaw] = match;
    const displayName = displayRaw.trim();
    if (!displayName) continue;
    if (modelId.length < 2 || modelId.length > 128) continue;
    if (!/^[A-Za-z0-9][A-Za-z0-9._:/-]*$/.test(modelId)) continue;
    if (modelId.endsWith(':') || SKIP_MODEL_TOKENS.has(modelId.toLowerCase())) continue;
    if (seen.has(modelId)) continue;
    seen.add(modelId);
    models.push({ model: modelId, displayName, isDefault: false });
  }

  const trimmedHint = defaultHint?.trim();
  const hinted = trimmedHint ? models.find((item) => item.model === trimmedHint) : null;
  if (hinted) {
    hinted.isDefault = true;
  } else if (models.length > 0) {
    models[0].isDefault = true;
  }
  return models;
}

export function probeAntigravity() {
  const binary = resolveAgyBinary();
  if (!binary) {
    return {
      available: false,
      binary: null,
      defaultModel: null,
      modelsCount: 0,
      models: [],
      error: '未检测到本机 Antigravity CLI（agy），请安装并登录 Antigravity 后重试。',
    };
  }

  const result = spawnSync(binary, ['models'], {
    cwd: tmpdir(),
    encoding: 'utf8',
    timeout: 15_000,
    windowsHide: true,
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  if (result.error) {
    return {
      available: false,
      binary,
      defaultModel: null,
      modelsCount: 0,
      models: [],
      error: `执行 agy models 失败：${result.error.message}`,
    };
  }

  if (result.status !== 0) {
    const errText = stripAnsi(result.stderr || result.stdout || '').trim().slice(0, 300);
    return {
      available: false,
      binary,
      defaultModel: null,
      modelsCount: 0,
      models: [],
      error: errText || `agy models 返回非零状态码（${result.status}）`,
    };
  }

  const models = parseAgyModelsOutput(result.stdout || '');
  if (models.length === 0) {
    return {
      available: false,
      binary,
      defaultModel: null,
      modelsCount: 0,
      models: [],
      error: '未能从 agy models 输出中解析到可用模型，请确认已完成 Antigravity 登录。',
    };
  }

  const defaultEntry = models.find((item) => item.isDefault) || models[0];
  return {
    available: true,
    binary,
    defaultModel: defaultEntry.model,
    modelsCount: models.length,
    models,
    error: null,
  };
}

function findPostgresBin(pgDataDir) {
  const hasTools = (dir) =>
    Boolean(dir) &&
    isFile(join(dir, `initdb${EXE_SUFFIX}`)) &&
    isFile(join(dir, `pg_ctl${EXE_SUFFIX}`)) &&
    isFile(join(dir, `psql${EXE_SUFFIX}`));

  const explicit = process.env.MARIO_TEST_PG_BIN?.trim() || process.env.PG_BIN?.trim();
  if (explicit && hasTools(resolve(explicit))) return resolve(explicit);

  const pgVersionFile = pgDataDir ? join(pgDataDir, 'PG_VERSION') : null;
  const requiredMajor =
    pgVersionFile && existsSync(pgVersionFile) ? readFileSync(pgVersionFile, 'utf8').trim() : null;

  const probe = spawnSync('pg_config', ['--bindir'], {
    encoding: 'utf8',
    timeout: 5_000,
    windowsHide: true,
  });
  if (probe.status === 0) {
    const fromConfig = probe.stdout.trim();
    if (hasTools(fromConfig)) return fromConfig;
  }

  const candidates = [];
  for (const brewOpt of ['/opt/homebrew/opt', '/usr/local/opt']) {
    if (!existsSync(brewOpt)) continue;
    try {
      const entries = readdirSync(brewOpt)
        .filter((name) => name === 'postgresql' || /^postgresql@\d+$/.test(name))
        .sort((a, b) => {
          const av = Number(a.split('@')[1] || 999);
          const bv = Number(b.split('@')[1] || 999);
          return bv - av;
        });
      for (const name of entries) {
        if (requiredMajor && name.includes('@') && name.split('@')[1] !== requiredMajor) continue;
        candidates.push(join(brewOpt, name, 'bin'));
      }
    } catch {
      /* ignore unreadable opt dirs */
    }
  }

  if (existsSync('/usr/lib/postgresql')) {
    try {
      const versions = readdirSync('/usr/lib/postgresql')
        .filter((v) => /^\d+$/.test(v))
        .sort((a, b) => Number(b) - Number(a));
      for (const version of versions) {
        if (requiredMajor && version !== requiredMajor) continue;
        candidates.push(join('/usr/lib/postgresql', version, 'bin'));
      }
    } catch {
      /* ignore */
    }
  }

  for (const dir of candidates) {
    if (hasTools(dir)) return dir;
  }

  throw new Error(
    '未找到本机 PostgreSQL 工具（initdb / pg_ctl / psql）。请安装 PostgreSQL 并确保 pg_config 在 PATH 中，或设置 MARIO_TEST_PG_BIN。',
  );
}

function runCommand(command, args, { env = {}, timeout = 30_000, cwd = tmpdir() } = {}) {
  return new Promise((resolveRun, rejectRun) => {
    const childEnv = { ...process.env, ...env };
    delete childEnv.PGSERVICE;
    delete childEnv.PGSERVICEFILE;
    delete childEnv.PGOPTIONS;
    const child = spawn(command, args, {
      cwd,
      env: childEnv,
      windowsHide: true,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      try {
        child.kill('SIGKILL');
      } catch {
        /* ignore */
      }
      rejectRun(new Error(`${command} 执行超时（${timeout}ms）`));
    }, timeout);

    child.stdout.on('data', (chunk) => {
      stdout += chunk.toString('utf8');
    });
    child.stderr.on('data', (chunk) => {
      stderr += chunk.toString('utf8');
    });
    child.once('error', (error) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      rejectRun(error);
    });
    child.once('exit', (code, signal) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (code === 0) {
        resolveRun({ stdout, stderr });
      } else {
        const detail = (stderr || stdout).trim().slice(-2000);
        rejectRun(
          new Error(`${command} 失败（${signal ?? code}）${detail ? `\n${detail}` : ''}`),
        );
      }
    });
  });
}

function checkPortAvailable(port) {
  return new Promise((resolveCheck) => {
    const server = createServer();
    server.once('error', () => resolveCheck(false));
    server.listen(port, '127.0.0.1', () => {
      server.close(() => resolveCheck(true));
    });
  });
}

function allocateFreePort() {
  return new Promise((resolvePort, rejectPort) => {
    const server = createServer();
    server.once('error', rejectPort);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address();
      const port = typeof address === 'object' && address ? address.port : 0;
      server.close(() => resolvePort(port));
    });
  });
}

async function pickPort(preferred) {
  if (Number.isInteger(preferred) && preferred >= 1 && preferred <= 65535) {
    if (await checkPortAvailable(preferred)) return preferred;
  }
  return allocateFreePort();
}

function readPostmasterPort(pgDataDir) {
  const pidFile = join(pgDataDir, 'postmaster.pid');
  if (!existsSync(pidFile)) return null;
  try {
    const lines = readFileSync(pidFile, 'utf8').split(/\r?\n/);
    const port = Number(lines[3]?.trim());
    return Number.isInteger(port) && port >= 1 && port <= 65535 ? port : null;
  } catch {
    return null;
  }
}

function isPostgresRunning(pgBin, pgDataDir) {
  if (!existsSync(join(pgDataDir, 'PG_VERSION'))) return false;
  const status = spawnSync(join(pgBin, `pg_ctl${EXE_SUFFIX}`), ['-D', pgDataDir, 'status'], {
    stdio: 'ignore',
    windowsHide: true,
    timeout: 5_000,
  });
  return status.status === 0;
}

async function ensurePostgres(dir, preferredPort) {
  const pgDataDir = join(dir, 'postgres');
  const pgLog = join(dir, 'postgres.log');
  const password = readOrCreateSecret(dir, 'password', () => randomBytes(24).toString('hex'));
  const passwordFile = join(dir, 'password');
  const pgBin = findPostgresBin(pgDataDir);
  const pgTool = (name) => join(pgBin, `${name}${EXE_SUFFIX}`);

  if (!existsSync(join(pgDataDir, 'PG_VERSION'))) {
    await runCommand(pgTool('initdb'), [
      '-D',
      pgDataDir,
      '-U',
      PG_USER,
      '-A',
      'scram-sha-256',
      '--pwfile',
      passwordFile,
      '--encoding=UTF8',
      '--no-locale',
    ]);
  }

  let pgPort = null;
  if (isPostgresRunning(pgBin, pgDataDir)) {
    pgPort = readPostmasterPort(pgDataDir) || preferredPort;
    if (!pgPort) {
      throw new Error('PostgreSQL 已在运行，但无法确定监听端口。请先执行 stop_mario 重启实例。');
    }
  } else {
    pgPort = await pickPort(preferredPort || 55437);
    const startOpts = `-h 127.0.0.1 -p ${pgPort} -c unix_socket_directories=`;
    await runCommand(pgTool('pg_ctl'), [
      '-D',
      pgDataDir,
      '-l',
      pgLog,
      '-w',
      '-t',
      '30',
      '-o',
      startOpts,
      'start',
    ]);
  }

  const pgEnv = {
    PGHOST: '127.0.0.1',
    PGPORT: String(pgPort),
    PGUSER: PG_USER,
    PGPASSWORD: password,
    PGDATABASE: 'postgres',
  };
  const check = await runCommand(
    pgTool('psql'),
    ['-X', '-At', '-c', `SELECT 1 FROM pg_database WHERE datname='${PG_DB}'`],
    { env: pgEnv },
  );
  if (!check.stdout.trim()) {
    await runCommand(
      pgTool('psql'),
      ['-X', '--set=ON_ERROR_STOP=1', '-c', `CREATE DATABASE ${PG_DB}`],
      { env: pgEnv },
    );
  }

  return {
    pgBin,
    pgDataDir,
    pgPort,
    databaseUrl: `postgresql://${PG_USER}:${password}@127.0.0.1:${pgPort}/${PG_DB}`,
  };
}

function resolveMarioServerBinary() {
  const explicit = process.env.MARIO_SERVER_BIN?.trim();
  if (explicit) {
    const resolved = resolve(explicit);
    if (isFile(resolved)) return resolved;
    throw new Error(`MARIO_SERVER_BIN 指向的文件不存在：${resolved}`);
  }

  const repoRoot = resolve(PLUGIN_ROOT, '..');
  const cargoTarget = process.env.CARGO_TARGET_DIR?.trim()
    ? resolve(repoRoot, process.env.CARGO_TARGET_DIR.trim())
    : join(repoRoot, 'server', 'target');
  const binName = `mario-server${EXE_SUFFIX}`;

  const candidates = [
    join(PLUGIN_ROOT, 'bin', binName),
    join(cargoTarget, 'release', binName),
    join(cargoTarget, 'debug', binName),
  ];
  for (const candidate of candidates) {
    if (isFile(candidate)) return candidate;
  }

  throw new Error(
    '未找到 mario-server 可执行文件。请先运行 npm run plugin:build 构建插件产物，或设置 MARIO_SERVER_BIN。',
  );
}

function resolveWebDir() {
  const explicit = process.env.MARIO_WEB_DIR?.trim();
  if (explicit) {
    const resolved = resolve(explicit);
    if (isFile(join(resolved, 'index.html'))) return resolved;
  }
  const repoRoot = resolve(PLUGIN_ROOT, '..');
  const candidates = [
    join(PLUGIN_ROOT, 'web'),
    join(repoRoot, 'outputs', 'web'),
    join(repoRoot, 'client', 'dist'),
  ];
  for (const dir of candidates) {
    if (isFile(join(dir, 'index.html'))) return dir;
  }
  return null;
}

async function isServerHealthy(url) {
  try {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 2_500);
    try {
      const response = await fetch(`${url}/api/server`, { signal: controller.signal });
      return response.status === 200;
    } finally {
      clearTimeout(timer);
    }
  } catch {
    return false;
  }
}

function tailLog(filePath, maxBytes = 4096) {
  if (!existsSync(filePath)) return '';
  try {
    const raw = readFileSync(filePath, 'utf8');
    return raw.slice(-maxBytes).trim();
  } catch {
    return '';
  }
}

async function waitForServerReady(url, pid, logPath, timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await isServerHealthy(url)) return;
    if (!isProcessAlive(pid)) {
      const log = tailLog(logPath);
      throw new Error(`mario-server 启动后提前退出${log ? `：\n${log}` : ''}`);
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  const log = tailLog(logPath);
  throw new Error(`等待 mario-server 就绪超时（${timeoutMs}ms）${log ? `：\n${log}` : ''}`);
}

function launchBrowser(url) {
  try {
    let command;
    let args;
    if (process.platform === 'darwin') {
      command = 'open';
      args = [url];
    } else if (process.platform === 'win32') {
      command = 'cmd';
      args = ['/c', 'start', '', url];
    } else {
      command = 'xdg-open';
      args = [url];
    }
    const child = spawn(command, args, {
      detached: true,
      stdio: 'ignore',
      windowsHide: true,
    });
    child.on('error', () => {
      /* best effort in headless environments */
    });
    child.unref();
  } catch {
    /* ignore browser launch failure */
  }
}

async function handleOpenMario(args = {}) {
  const openBrowser = args.openBrowser !== false;
  const requestedPort =
    args.port !== undefined && args.port !== null ? Number(args.port) : DEFAULT_PORT;
  const dir = dataDirectory();
  const agy = probeAntigravity();
  const existing = readRuntime(dir);

  if (existing && isProcessAlive(existing.pid) && (await isServerHealthy(existing.url))) {
    if (openBrowser) launchBrowser(existing.url);
    return {
      url: existing.url,
      apiUrl: existing.apiUrl || `${existing.url}/api`,
      status: 'reused',
      dataDir: dir,
      antigravityAvailable: agy.available,
      defaultModel: existing.antigravityDefaultModel || agy.defaultModel,
      modelsCount: agy.modelsCount,
    };
  }

  const serverBin = resolveMarioServerBinary();
  const webDir = resolveWebDir();
  const masterKey = readOrCreateSecret(dir, 'master-key', () => randomBytes(32).toString('base64'));
  const pg = await ensurePostgres(dir, existing?.pgPort);
  const port = await pickPort(requestedPort);
  const url = `http://127.0.0.1:${port}`;
  const apiUrl = `${url}/api`;
  const logPath = join(dir, 'mario-server.log');

  const childEnv = { ...process.env };
  delete childEnv.MARIO_AGENT_URL;
  delete childEnv.MARIO_AGENT_TOKEN;
  delete childEnv.OPENAI_API_KEY;
  delete childEnv.OPENAI_MODEL;
  childEnv.DATABASE_URL = pg.databaseUrl;
  childEnv.MARIO_MASTER_KEY = masterKey;
  childEnv.MARIO_HOST = '127.0.0.1';
  if (webDir) {
    childEnv.MARIO_WEB_DIR = webDir;
  } else {
    delete childEnv.MARIO_WEB_DIR;
  }
  if (agy.binary) {
    childEnv.MARIO_ANTIGRAVITY_BIN = agy.binary;
  } else {
    delete childEnv.MARIO_ANTIGRAVITY_BIN;
  }
  if (agy.defaultModel) {
    childEnv.MARIO_ANTIGRAVITY_DEFAULT_MODEL = agy.defaultModel;
  } else {
    delete childEnv.MARIO_ANTIGRAVITY_DEFAULT_MODEL;
  }

  const logFd = openSync(logPath, 'a', 0o600);
  let child;
  try {
    child = spawn(serverBin, ['--port', String(port)], {
      cwd: dir,
      env: childEnv,
      detached: true,
      windowsHide: true,
      stdio: ['ignore', logFd, logFd],
    });
  } finally {
    closeSync(logFd);
  }
  child.unref();

  try {
    await waitForServerReady(url, child.pid, logPath);
  } catch (error) {
    if (isProcessAlive(child.pid)) {
      try {
        process.kill(child.pid, 'SIGTERM');
      } catch {
        /* ignore */
      }
    }
    throw error;
  }

  writeRuntime(dir, {
    pid: child.pid,
    port,
    pgPort: pg.pgPort,
    url,
    apiUrl,
    antigravityDefaultModel: agy.defaultModel,
    startedAt: new Date().toISOString(),
  });

  if (openBrowser) launchBrowser(url);

  return {
    url,
    apiUrl,
    status: 'started',
    dataDir: dir,
    antigravityAvailable: agy.available,
    defaultModel: agy.defaultModel,
    modelsCount: agy.modelsCount,
  };
}

async function handleMarioStatus() {
  const dir = dataDirectory();
  const runtime = readRuntime(dir);
  const agy = probeAntigravity();
  const pgDataDir = join(dir, 'postgres');

  let pgRunning = false;
  let pgPort = runtime?.pgPort ?? readPostmasterPort(pgDataDir);
  try {
    const pgBin = findPostgresBin(pgDataDir);
    pgRunning = isPostgresRunning(pgBin, pgDataDir);
    if (pgRunning) pgPort = readPostmasterPort(pgDataDir) ?? pgPort;
  } catch {
    pgRunning = false;
  }

  const running =
    Boolean(runtime) &&
    isProcessAlive(runtime.pid) &&
    (await isServerHealthy(runtime.url));

  return {
    running,
    status: running ? 'running' : 'stopped',
    url: running ? runtime.url : null,
    apiUrl: running ? runtime.apiUrl || `${runtime.url}/api` : null,
    pid: running ? runtime.pid : null,
    port: running ? runtime.port : null,
    pgRunning,
    pgPort: pgRunning ? pgPort : null,
    dataDir: dir,
    antigravityAvailable: agy.available,
    defaultModel: runtime?.antigravityDefaultModel || agy.defaultModel,
    modelsCount: agy.modelsCount,
    antigravityError: agy.error,
  };
}

async function handleListAntigravityModels() {
  const agy = probeAntigravity();
  return {
    available: agy.available,
    defaultModel: agy.defaultModel,
    modelsCount: agy.modelsCount,
    models: agy.models,
    error: agy.error,
  };
}

async function waitForExit(pid, timeoutMs = 5_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (!isProcessAlive(pid)) return true;
    await new Promise((r) => setTimeout(r, 100));
  }
  return !isProcessAlive(pid);
}

async function handleStopMario() {
  const dir = dataDirectory();
  const runtime = readRuntime(dir);
  let serverStopped = false;
  let postgresStopped = false;

  if (runtime?.pid && isProcessAlive(runtime.pid)) {
    try {
      process.kill(runtime.pid, 'SIGTERM');
      const exited = await waitForExit(runtime.pid, 5_000);
      if (!exited) {
        process.kill(runtime.pid, 'SIGKILL');
        await waitForExit(runtime.pid, 2_000);
      }
      serverStopped = true;
    } catch {
      serverStopped = !isProcessAlive(runtime.pid);
    }
  }

  const pgDataDir = join(dir, 'postgres');
  if (existsSync(join(pgDataDir, 'PG_VERSION'))) {
    try {
      const pgBin = findPostgresBin(pgDataDir);
      if (isPostgresRunning(pgBin, pgDataDir)) {
        await runCommand(join(pgBin, `pg_ctl${EXE_SUFFIX}`), [
          '-D',
          pgDataDir,
          '-m',
          'fast',
          '-w',
          'stop',
        ]);
        postgresStopped = true;
      }
    } catch {
      /* ignore if already stopped */
    }
  }

  removeRuntime(dir);
  return {
    stopped: true,
    serverStopped,
    postgresStopped,
    dataDir: dir,
  };
}

async function dispatchTool(name, args) {
  switch (name) {
    case 'open_mario':
      return handleOpenMario(args);
    case 'mario_status':
      return handleMarioStatus();
    case 'list_antigravity_models':
      return handleListAntigravityModels();
    case 'stop_mario':
      return handleStopMario();
    default:
      throw new Error(`未知工具：${name}`);
  }
}

function sendJsonRpc(message) {
  process.stdout.write(`${JSON.stringify(message)}\n`);
}

async function handleRequest(request) {
  if (!request || typeof request !== 'object') return;
  const { id, method, params } = request;

  // Notifications carry no `id` and expect no response.
  if (id === undefined) return;

  try {
    if (method === 'initialize') {
      sendJsonRpc({
        jsonrpc: '2.0',
        id,
        result: {
          protocolVersion: params?.protocolVersion || '2024-11-05',
          capabilities: { tools: {} },
          serverInfo: {
            name: 'mario-plugin',
            version: PLUGIN_VERSION,
          },
        },
      });
      return;
    }

    if (method === 'ping') {
      sendJsonRpc({ jsonrpc: '2.0', id, result: {} });
      return;
    }

    if (method === 'tools/list') {
      sendJsonRpc({
        jsonrpc: '2.0',
        id,
        result: { tools: TOOL_DEFINITIONS },
      });
      return;
    }

    if (method === 'tools/call') {
      const toolName = params?.name;
      const toolArgs = params?.arguments ?? {};
      if (!TOOL_DEFINITIONS.some((tool) => tool.name === toolName)) {
        sendJsonRpc({
          jsonrpc: '2.0',
          id,
          error: { code: -32602, message: `Unknown tool: ${toolName}` },
        });
        return;
      }
      try {
        const payload = await dispatchTool(toolName, toolArgs);
        sendJsonRpc({
          jsonrpc: '2.0',
          id,
          result: {
            content: [{ type: 'text', text: JSON.stringify(payload, null, 2) }],
            structuredContent: payload,
            isError: false,
          },
        });
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        sendJsonRpc({
          jsonrpc: '2.0',
          id,
          result: {
            content: [{ type: 'text', text: message }],
            isError: true,
          },
        });
      }
      return;
    }

    sendJsonRpc({
      jsonrpc: '2.0',
      id,
      error: { code: -32601, message: `Method not found: ${method}` },
    });
  } catch (error) {
    sendJsonRpc({
      jsonrpc: '2.0',
      id,
      error: {
        code: -32603,
        message: error instanceof Error ? error.message : String(error),
      },
    });
  }
}

function startStdioServer() {
  const rl = createInterface({
    input: process.stdin,
    crlfDelay: Infinity,
  });

  let chain = Promise.resolve();
  rl.on('line', (line) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    let parsed;
    try {
      parsed = JSON.parse(trimmed);
    } catch {
      sendJsonRpc({
        jsonrpc: '2.0',
        id: null,
        error: { code: -32700, message: 'Parse error' },
      });
      return;
    }
    chain = chain.then(() => handleRequest(parsed));
  });
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  startStdioServer();
}
