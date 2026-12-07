import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import test from 'node:test';
import { TOOL_DEFINITIONS } from '../plugin/bin/server.mjs';
import { findAgyBinary } from './antigravity-plugin.mjs';

const ROOT = resolve(import.meta.dirname, '..');
const PLUGIN_DIR = resolve(ROOT, 'plugin');

function writeExecutable(filePath, content) {
  writeFileSync(filePath, content, { mode: 0o755 });
  if (process.platform !== 'win32') chmodSync(filePath, 0o755);
}

function createRpcClient(child) {
  const pending = new Map();
  let nextId = 1;
  const rl = createInterface({ input: child.stdout, crlfDelay: Infinity });
  rl.on('line', (line) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    const message = JSON.parse(trimmed);
    if (message.id !== undefined && pending.has(message.id)) {
      const { resolve: res } = pending.get(message.id);
      pending.delete(message.id);
      res(message);
    }
  });
  return {
    request(method, params = {}) {
      const id = nextId++;
      return new Promise((resolveReq, rejectReq) => {
        const timer = setTimeout(() => {
          pending.delete(id);
          rejectReq(new Error(`JSON-RPC ${method} timed out`));
        }, 15_000);
        pending.set(id, {
          resolve(msg) {
            clearTimeout(timer);
            resolveReq(msg);
          },
        });
        child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`);
      });
    },
    notify(method, params = {}) {
      child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method, params })}\n`);
    },
    close() {
      rl.close();
      child.stdin.end();
    },
  };
}

test('plugin manifest, mcp_config, SKILL.md, and MCP tool names satisfy Antigravity limits', () => {
  const rootPkg = JSON.parse(readFileSync(resolve(ROOT, 'package.json'), 'utf8'));
  const manifest = JSON.parse(readFileSync(resolve(PLUGIN_DIR, 'plugin.json'), 'utf8'));
  assert.equal(manifest.name, 'mario');
  assert.equal(manifest.displayName, 'Mario');
  assert.equal(manifest.version, rootPkg.version);
  assert.ok(manifest.description?.length > 10);
  assert.ok(existsSync(resolve(PLUGIN_DIR, manifest.logo)), 'plugin logo file must exist');
  assert.ok(Array.isArray(manifest.suggestedPrompts) && manifest.suggestedPrompts.length >= 3);

  const mcpConfig = JSON.parse(readFileSync(resolve(PLUGIN_DIR, 'mcp_config.json'), 'utf8'));
  assert.deepEqual(mcpConfig.mcpServers.app, {
    command: 'bash',
    args: ['${PLUGIN_ROOT}/bin/mario-mcp'],
  });

  const launcher = resolve(PLUGIN_DIR, 'bin/mario-mcp');
  assert.ok(existsSync(launcher), 'plugin/bin/mario-mcp must exist');
  if (process.platform !== 'win32') {
    assert.ok((statSync(launcher).mode & 0o111) !== 0, 'plugin/bin/mario-mcp must be executable');
  }

  const skill = readFileSync(resolve(PLUGIN_DIR, 'skills/mario/SKILL.md'), 'utf8');
  assert.match(skill, /^---\n[\s\S]*?\bname:\s*mario\b[\s\S]*?\bdescription:/);
  for (const tool of ['open_mario', 'mario_status', 'list_antigravity_models', 'stop_mario']) {
    assert.ok(skill.includes(tool), `SKILL.md must reference ${tool}`);
  }

  const prefix = 'mcp_mario_app_';
  assert.equal(prefix.length, 14);
  assert.deepEqual(
    TOOL_DEFINITIONS.map((t) => t.name),
    ['open_mario', 'mario_status', 'list_antigravity_models', 'stop_mario'],
  );
  for (const tool of TOOL_DEFINITIONS) {
    assert.ok(
      prefix.length + tool.name.length <= 64,
      `tool ${prefix}${tool.name} exceeds Antigravity 64-char limit`,
    );
  }
});

test('MCP stdio lifecycle: initialize, list models with ANSI spinner, open/reuse/stop mock Mario', async () => {
  const sandbox = mkdtempSync(join(tmpdir(), 'mario-plugin-test-'));
  const pluginData = join(sandbox, 'plugin-data');
  const mockBin = join(sandbox, 'bin');
  const mockPgBin = join(sandbox, 'pg-bin');
  const mockWebDir = join(sandbox, 'web');
  const capturedEnvFile = join(sandbox, 'mario-server-env.json');
  const pgStopMarker = join(sandbox, 'pg-stopped.txt');
  mkdirSync(mockBin, { recursive: true });
  mkdirSync(mockPgBin, { recursive: true });
  mkdirSync(mockWebDir, { recursive: true });
  writeFileSync(join(mockWebDir, 'index.html'), '<!doctype html><title>Mario</title>\n');

  // Mock agy CLI with ANSI escape codes and \r spinner frames.
  const mockAgy = join(mockBin, 'agy');
  writeExecutable(
    mockAgy,
    `#!/usr/bin/env bash
set -euo pipefail
if [[ "\${1:-}" == "models" ]]; then
  printf '\\033[?25l\\r⠋ Fetching available models...\\r⠙ Fetching available models...\\r\\033[2Kgemini-4-neon-high             Gemini 4 Neon (High)\\n'
  printf '\\033[32mclaude-opus-5-5-high\\033[0m           Claude Opus 5.5 (High)\\n'
  exit 0
fi
exit 1
`,
  );

  // Mock PostgreSQL tools (initdb / pg_ctl / psql) to test cluster lifecycle offline.
  writeExecutable(
    join(mockPgBin, 'initdb'),
    `#!/usr/bin/env bash
set -euo pipefail
DATA_DIR=""
while [[ $# -gt 0 ]]; do
  if [[ "$1" == "-D" ]]; then DATA_DIR="$2"; shift 2; else shift; fi
done
mkdir -p "$DATA_DIR"
echo "16" > "$DATA_DIR/PG_VERSION"
`,
  );
  writeExecutable(
    join(mockPgBin, 'pg_ctl'),
    `#!/usr/bin/env bash
set -euo pipefail
DATA_DIR=""
OPTS=""
ACTION=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -D) DATA_DIR="$2"; shift 2 ;;
    -l|-t|-m) shift 2 ;;
    -o) OPTS="$2"; shift 2 ;;
    -w) shift ;;
    start|stop|status) ACTION="$1"; shift ;;
    *) shift ;;
  esac
done
case "$ACTION" in
  status)
    [[ -f "$DATA_DIR/postmaster.pid" ]]
    ;;
  start)
    PORT=$(printf '%s' "$OPTS" | sed -n 's/.*-p \\([0-9][0-9]*\\).*/\\1/p')
    printf '999999\\n%s\\n1\\n%s\\n' "$DATA_DIR" "\${PORT:-55437}" > "$DATA_DIR/postmaster.pid"
    ;;
  stop)
    rm -f "$DATA_DIR/postmaster.pid"
    echo "stopped" > "${pgStopMarker}"
    ;;
esac
`,
  );
  writeExecutable(
    join(mockPgBin, 'psql'),
    `#!/usr/bin/env bash
set -euo pipefail
echo "1"
`,
  );

  // Mock mario-server executable using Node HTTP server.
  const mockServer = join(mockBin, 'mario-server');
  writeExecutable(
    mockServer,
    `#!${process.execPath}
import { createServer } from 'node:http';
import { writeFileSync } from 'node:fs';

let port = 4217;
for (let i = 2; i < process.argv.length; i++) {
  if (process.argv[i] === '--port') port = Number(process.argv[++i]);
}
writeFileSync(${JSON.stringify(capturedEnvFile)}, JSON.stringify({
  port,
  DATABASE_URL: process.env.DATABASE_URL ?? null,
  MARIO_MASTER_KEY: process.env.MARIO_MASTER_KEY ?? null,
  MARIO_WEB_DIR: process.env.MARIO_WEB_DIR ?? null,
  MARIO_HOST: process.env.MARIO_HOST ?? null,
  MARIO_ANTIGRAVITY_BIN: process.env.MARIO_ANTIGRAVITY_BIN ?? null,
  MARIO_ANTIGRAVITY_DEFAULT_MODEL: process.env.MARIO_ANTIGRAVITY_DEFAULT_MODEL ?? null,
  MARIO_AGENT_URL: process.env.MARIO_AGENT_URL ?? null,
  OPENAI_API_KEY: process.env.OPENAI_API_KEY ?? null,
  OPENAI_MODEL: process.env.OPENAI_MODEL ?? null,
}));
const server = createServer((req, res) => {
  if (req.url === '/api/server') {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ mode: 'hosted', database: 'postgresql', protocol: 1 }));
    return;
  }
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end('<h1>Mario</h1>');
});
server.listen(port, '127.0.0.1');
process.on('SIGTERM', () => server.close(() => process.exit(0)));
`,
  );

  const child = spawn('bash', [resolve(PLUGIN_DIR, 'bin/mario-mcp')], {
    cwd: sandbox,
    env: {
      ...process.env,
      PLUGIN_ROOT: PLUGIN_DIR,
      PLUGIN_DATA: pluginData,
      MARIO_ANTIGRAVITY_BIN: mockAgy,
      MARIO_TEST_PG_BIN: mockPgBin,
      MARIO_SERVER_BIN: mockServer,
      MARIO_WEB_DIR: mockWebDir,
      MARIO_AGENT_URL: 'http://should-be-cleared.invalid',
      OPENAI_API_KEY: 'sk-should-be-cleared',
      OPENAI_MODEL: 'gpt-should-be-cleared',
    },
    stdio: ['pipe', 'pipe', 'pipe'],
  });

  const rpc = createRpcClient(child);
  try {
    const init = await rpc.request('initialize', {
      protocolVersion: '2024-11-05',
      capabilities: {},
      clientInfo: { name: 'test-client', version: '1.0.0' },
    });
    assert.equal(init.result.serverInfo.name, 'mario-plugin');
    rpc.notify('notifications/initialized');

    const ping = await rpc.request('ping');
    assert.deepEqual(ping.result, {});

    const listed = await rpc.request('tools/list');
    assert.equal(listed.result.tools.length, 4);

    const modelsResp = await rpc.request('tools/call', {
      name: 'list_antigravity_models',
      arguments: {},
    });
    assert.equal(modelsResp.result.isError, false);
    const modelsData = JSON.parse(modelsResp.result.content[0].text);
    assert.equal(modelsData.available, true);
    assert.equal(modelsData.defaultModel, 'gemini-4-neon-high');
    assert.equal(modelsData.modelsCount, 2);
    assert.deepEqual(modelsData.models, [
      { model: 'gemini-4-neon-high', displayName: 'Gemini 4 Neon (High)', isDefault: true },
      { model: 'claude-opus-5-5-high', displayName: 'Claude Opus 5.5 (High)', isDefault: false },
    ]);

    const statusBefore = JSON.parse(
      (await rpc.request('tools/call', { name: 'mario_status', arguments: {} })).result.content[0]
        .text,
    );
    assert.equal(statusBefore.running, false);
    assert.equal(statusBefore.antigravityAvailable, true);
    assert.equal(statusBefore.modelsCount, 2);

    const started = JSON.parse(
      (
        await rpc.request('tools/call', {
          name: 'open_mario',
          arguments: { openBrowser: false, port: 0 },
        })
      ).result.content[0].text,
    );
    assert.equal(started.status, 'started');
    assert.match(started.url, /^http:\/\/127\.0\.0\.1:\d+$/);
    assert.equal(started.apiUrl, `${started.url}/api`);
    assert.equal(started.dataDir, pluginData);
    assert.equal(started.antigravityAvailable, true);
    assert.equal(started.defaultModel, 'gemini-4-neon-high');
    assert.equal(started.modelsCount, 2);

    // Check secret file permissions & injected env vars.
    if (process.platform !== 'win32') {
      assert.equal(statSync(pluginData).mode & 0o777, 0o700);
      assert.equal(statSync(join(pluginData, 'master-key')).mode & 0o777, 0o600);
      assert.equal(statSync(join(pluginData, 'password')).mode & 0o777, 0o600);
    }
    const injected = JSON.parse(readFileSync(capturedEnvFile, 'utf8'));
    assert.match(injected.DATABASE_URL, /^postgresql:\/\/mario_plugin:[^@]+@127\.0\.0\.1:\d+\/mario_plugin$/);
    assert.equal(Buffer.from(injected.MARIO_MASTER_KEY, 'base64').length, 32);
    assert.equal(injected.MARIO_WEB_DIR, mockWebDir);
    assert.equal(injected.MARIO_HOST, '127.0.0.1');
    assert.equal(injected.MARIO_ANTIGRAVITY_BIN, mockAgy);
    assert.equal(injected.MARIO_ANTIGRAVITY_DEFAULT_MODEL, 'gemini-4-neon-high');
    assert.equal(injected.MARIO_AGENT_URL, null);
    assert.equal(injected.OPENAI_API_KEY, null);
    assert.equal(injected.OPENAI_MODEL, null);

    // Reusing running instance should not respawn.
    const reused = JSON.parse(
      (
        await rpc.request('tools/call', {
          name: 'open_mario',
          arguments: { openBrowser: false },
        })
      ).result.content[0].text,
    );
    assert.equal(reused.status, 'reused');
    assert.equal(reused.url, started.url);

    const statusRunning = JSON.parse(
      (await rpc.request('tools/call', { name: 'mario_status', arguments: {} })).result.content[0]
        .text,
    );
    assert.equal(statusRunning.running, true);
    assert.equal(statusRunning.pgRunning, true);
    assert.equal(statusRunning.url, started.url);

    // Stop cleanly terminates server & postgres and removes runtime.json.
    const stopped = JSON.parse(
      (await rpc.request('tools/call', { name: 'stop_mario', arguments: {} })).result.content[0]
        .text,
    );
    assert.equal(stopped.stopped, true);
    assert.equal(stopped.serverStopped, true);
    assert.equal(stopped.postgresStopped, true);
    assert.ok(existsSync(pgStopMarker), 'pg_ctl stop should have been called');
    assert.ok(!existsSync(join(pluginData, 'runtime.json')), 'runtime.json should be cleaned up');

    const statusAfter = JSON.parse(
      (await rpc.request('tools/call', { name: 'mario_status', arguments: {} })).result.content[0]
        .text,
    );
    assert.equal(statusAfter.running, false);
  } finally {
    // Ensure any stray server process is stopped before cleaning up temp directory.
    try {
      await rpc.request('tools/call', { name: 'stop_mario', arguments: {} });
    } catch {
      /* ignore */
    }
    rpc.close();
    child.kill('SIGTERM');
    rmSync(sandbox, { recursive: true, force: true });
  }
});

test('antigravity-plugin.mjs install --dry-run does not modify user plugins directory', () => {
  const dryBundle = join(tmpdir(), `mario-dry-bundle-${Date.now()}`);
  const result = spawnSync(
    process.execPath,
    [
      resolve(ROOT, 'scripts/antigravity-plugin.mjs'),
      'install',
      '--dry-run',
      '--skip-build',
      '--bundle-dir',
      dryBundle,
    ],
    { cwd: ROOT, encoding: 'utf8' },
  );
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /\[dry-run\].*plugin install/);
  assert.ok(result.stdout.includes(dryBundle));
});

test('agy plugin validate --strict passes on plugin/ when agy CLI is installed', (t) => {
  const agy = findAgyBinary();
  if (!agy) {
    t.skip('agy CLI not installed in this environment');
    return;
  }
  const result = spawnSync(agy, ['plugin', 'validate', '--strict', '--json', PLUGIN_DIR], {
    cwd: ROOT,
    encoding: 'utf8',
    timeout: 15_000,
  });
  assert.equal(
    result.status,
    0,
    `agy plugin validate --strict failed:\nstdout:\n${result.stdout}\nstderr:\n${result.stderr}`,
  );
});
