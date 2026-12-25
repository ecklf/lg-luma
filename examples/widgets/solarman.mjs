// Optional, owner-run SOLARMAN Smart → solar.lua bridge. See WIDGETS.md.
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { isIPv4 } from 'node:net';
import { fileURLToPath } from 'node:url';

function privateAddress(ip) {
  return isIPv4(ip) && /^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(ip);
}

// Only project the microinverter's aggregate values. The numbered energy
// channels (Etdy_ge1 etc.) are individual inputs, not the whole inverter.
function snapshot(device, serial) {
  if (device.deviceSn !== serial) throw new Error('Wrong device');
  const status = new Map([
    [1, 'online'],
    [2, 'alarm'],
    [3, 'offline'],
  ]).get(device.deviceState);
  if (!status) throw new Error('Unknown device state');
  const points = new Map((device.dataList ?? []).map((point) => [point.key, point]));
  function read(key, unit) {
    const point = points.get(key);
    if (!point || point.value == null || point.value === '') return undefined;
    const raw = point.value;
    const value = typeof raw === 'string' && /^\d+(?:\.\d+)?$/.test(raw) ? Number(raw) : raw;
    if (
      point.unit !== unit ||
      !Number.isFinite(value) ||
      value < 0 ||
      value > Number.MAX_SAFE_INTEGER
    ) {
      throw new Error('Invalid solar reading');
    }
    return value;
  }
  const updatedAt = device.collectionTime;
  if (!Number.isSafeInteger(updatedAt) || updatedAt <= 0) {
    if (status !== 'online') return { status };
    throw new Error('Missing collection time');
  }
  const watts = status === 'online' ? read('APo_t1', 'W') : undefined;
  if (status === 'online' && watts === undefined) throw new Error('Missing AC power');
  return {
    status,
    watts,
    todayKwh: read('Etdy_ge0', 'kWh'),
    totalKwh: read('Et_ge0', 'kWh'),
    updatedAt,
  };
}

export function createBridge(env, request = fetch) {
  const {
    BRIDGE_IP,
    TV_IP,
    SOLARMAN_APP_ID: appId,
    SOLARMAN_APP_SECRET: appSecret,
    SOLARMAN_EMAIL: email,
    SOLARMAN_PASSWORD,
    SOLARMAN_SN: deviceSn,
  } = env;
  if (!privateAddress(BRIDGE_IP) || !privateAddress(TV_IP)) {
    throw new Error('Set BRIDGE_IP and TV_IP to private IPv4 addresses.');
  }
  if (!appId || !appSecret || !email || !SOLARMAN_PASSWORD || !deviceSn) {
    throw new Error('Missing SOLARMAN configuration. See WIDGETS.md.');
  }
  const region = env.SOLARMAN_REGION ?? 'global';
  if (region !== 'global' && region !== 'china') {
    throw new Error('SOLARMAN_REGION must be global or china.');
  }
  const password = createHash('sha256').update(SOLARMAN_PASSWORD).digest('hex');
  const origin =
    region === 'china' ? 'https://api.solarmanpv.com' : 'https://globalapi.solarmanpv.com';
  let token;
  let expires = 0;

  async function post(path, body, signal, bearer) {
    const headers = { 'Content-Type': 'application/json' };
    if (bearer) headers.Authorization = `bearer ${bearer}`;
    const response = await request(`${origin}/${path}`, {
      method: 'POST',
      headers,
      body: JSON.stringify(body),
      signal,
      redirect: 'error',
    });
    if (response.status === 401) expires = 0;
    if (!response.ok) {
      await response.body?.cancel();
      throw new Error('HTTP error');
    }
    const chunks = [];
    let length = 0;
    for await (const chunk of response.body) {
      length += chunk.length;
      if (length > 65536) throw new Error('Oversized response');
      chunks.push(chunk);
    }
    const data = JSON.parse(Buffer.concat(chunks).toString());
    if (data.success !== true) {
      if (Number(data.code) === 2101019) expires = 0;
      throw new Error('SOLARMAN rejected request');
    }
    return data;
  }

  async function refresh() {
    // Both calls must fit inside Luma's five-second GET deadline.
    const signal = AbortSignal.timeout(4500);
    if (Date.now() >= expires) {
      const login = await post(
        `account/v1.0/token?appId=${encodeURIComponent(appId)}&language=en`,
        { email, password, appSecret },
        signal,
      );
      const seconds = Number(login.expires_in);
      if (
        typeof login.access_token !== 'string' ||
        !login.access_token ||
        !Number.isFinite(seconds) ||
        seconds <= 60
      ) {
        throw new Error('Invalid login response');
      }
      token = login.access_token;
      expires = Date.now() + (seconds - 60) * 1000;
    }
    const device = await post('device/v1.0/currentData?language=en', { deviceSn }, signal, token);
    return snapshot(device, deviceSn);
  }

  // Cache the in-flight promise, including failures, so repeated LAN requests
  // cannot repeatedly sign in or exhaust the annual API quota.
  let next = 0;
  let pending;
  return createServer(async (req, res) => {
    if (req.socket.remoteAddress !== TV_IP || req.method !== 'GET' || req.url !== '/solar.json') {
      return res.writeHead(404).end();
    }
    if (Date.now() >= next) {
      next = Date.now() + 300_000;
      pending = refresh().catch(() => {
        // Never log upstream bodies, credentials, request URLs or device IDs.
        console.warn(
          'Solar refresh failed. Check the connection, API account, inverter SN and MI fields.',
        );
        return null;
      });
    }
    const data = await pending;
    if (!data) return res.writeHead(502).end();
    res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
    res.end(JSON.stringify(data));
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const host = process.env.BRIDGE_IP;
  createBridge(process.env).listen(8787, host, () => {
    console.log(`Luma JSON · GET (LAN): http://${host}:8787/solar.json`);
  });
}
