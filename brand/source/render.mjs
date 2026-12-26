// Turns the pages listed in a jobs file into PNGs with a hidden Edge window.
// Usage: node render.mjs <jobs.json> <msedge.exe>. Each job is {src, w, h, out}. Called by make_kit.py.
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [jobsFile, edgePath] = process.argv.slice(2);
const jobs = JSON.parse(readFileSync(jobsFile, 'utf8'));
const profile = mkdtempSync(join(tmpdir(), 'camber-kit-edge-'));
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
// Edge speaks the DevTools protocol over a pipe (file descriptors 3 and 4), so nothing listens on a port.
const edge = spawn(edgePath, [
  '--headless=new', '--disable-gpu', '--disable-extensions', '--no-first-run', '--hide-scrollbars',
  '--allow-file-access-from-files', '--remote-debugging-pipe', `--user-data-dir=${profile}`, 'about:blank',
], { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });

try {
  let next = 0;
  let loaded;
  let buffer = '';
  const replies = {};
  edge.stdio[4].on('data', (chunk) => {
    buffer += chunk.toString('utf8');
    let end;
    while ((end = buffer.indexOf('\0')) >= 0) {
      const data = JSON.parse(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
      if (data.id && replies[data.id]) replies[data.id](data.result ?? data.error);
      else if (data.method === 'Page.loadEventFired') loaded?.();
    }
  });
  const call = (method, params = {}, sessionId) => new Promise((resolve) => {
    replies[++next] = resolve;
    edge.stdio[3].write(JSON.stringify({ id: next, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
  });
  const { targetInfos } = await call('Target.getTargets');
  const page = targetInfos.find((t) => t.type === 'page');
  if (!page) throw new Error('Edge opened no page.');
  const { sessionId } = await call('Target.attachToTarget', { targetId: page.targetId, flatten: true });
  const send = (method, params = {}) => call(method, params, sessionId);
  await send('Page.enable');
  for (const job of jobs) {
    await send('Emulation.setDeviceMetricsOverride', { width: job.w, height: job.h, deviceScaleFactor: 1, mobile: false });
    await send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } });
    const done = new Promise((resolve) => { loaded = resolve; });
    await send('Page.navigate', { url: job.src });
    await done;
    await send('Runtime.evaluate', {
      expression: 'Promise.all([document.fonts.ready, ...[...document.images].map(i => i.decode().catch(() => 0))]).then(() => 1)',
      awaitPromise: true,
    });
    const shot = await send('Page.captureScreenshot', { format: 'png' });
    writeFileSync(job.out, Buffer.from(shot.data, 'base64'));
  }
} finally {
  edge.kill();
  await wait(500);
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
}
