// A small MCP client for scripts: starts `procerion-cli mcp <project>` and calls its tools as an AI
// assistant does. The example projects are made with it (src/make.mjs in the templates 16-power-quality, 17-demand-ventilation,
// 18-hydronic-heating, 19-bottling-line, 20-traffic-lights and 21-model-railway).
import {spawn} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import {fileURLToPath} from 'node:url';

export const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));

/** The command line: PROCERION_CLI, else the one built in this repository. */
export function cli() {
  const name = process.platform === 'win32' ? 'procerion-cli.exe' : 'procerion-cli';
  const found = [process.env.PROCERION_CLI, path.join(root, 'crates/studio/target/release', name)].find(file => file && fs.existsSync(file));
  if (!found) throw Error('Set PROCERION_CLI to procerion-cli, or build Studio with --release.');
  return found;
}

/** `call(tool, arguments)` gives the tool's answer, and throws what it refuses. */
export async function open(project) {
  const child = spawn(cli(), ['mcp', project], {cwd: root, stdio: ['pipe', 'pipe', 'inherit']});
  const lines = readline.createInterface({input: child.stdout})[Symbol.asyncIterator]();
  let id = 0;
  const send = message => child.stdin.write(JSON.stringify({jsonrpc: '2.0', ...message}) + '\n');
  const ask = async (method, params) => {
    send({id: ++id, method, params});
    const line = await lines.next();
    if (line.done) throw Error('procerion-cli ended without an answer.');
    return JSON.parse(line.value);
  };
  await ask('initialize', {protocolVersion: '2025-06-18', capabilities: {}, clientInfo: {name: 'procerion-script', version: '1'}});
  send({method: 'notifications/initialized'});
  return {
    async call(name, given = {}) {
      const answer = await ask('tools/call', {name, arguments: given});
      const text = answer.result?.content?.[0]?.text ?? JSON.stringify(answer.error);
      if (answer.error || answer.result.isError) throw Error(`${name}: ${text}`);
      try { return JSON.parse(text); } catch { return text; }
    },
    close: () => new Promise(resolve => { child.on('exit', resolve); child.stdin.end(); }),
  };
}
