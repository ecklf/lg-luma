import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { createBridge } from '../examples/widgets/solarman.mjs';

const sample = JSON.parse(
  await readFile(new URL('../skills/luma-widget/examples/solar.json', import.meta.url), 'utf8'),
);
const config = {
  BRIDGE_IP: '192.168.1.10',
  TV_IP: '192.168.1.11',
  SOLARMAN_EMAIL: 'owner@example.org',
  SOLARMAN_APP_ID: 'example',
  SOLARMAN_APP_SECRET: 'example-secret',
  SOLARMAN_PASSWORD: 'abc',
  SOLARMAN_SN: 'example-inverter',
};
const login = { success: true, access_token: 'example-token', expires_in: '1200' };
const device = {
  success: true,
  deviceSn: config.SOLARMAN_SN,
  deviceType: 'MICRO_INVERTER',
  deviceState: 1,
  collectionTime: sample.updatedAt,
  dataList: [
    { key: 'Etdy_ge1', value: '0.22', unit: 'kWh' },
    { key: 'Et_ge0', value: '1248.71', unit: 'kWh' },
    { key: 'APo_t1', value: '482', unit: 'W' },
    { key: 'Etdy_ge0', value: '2.36', unit: 'kWh' },
    { key: 'SN1', value: 'not for the TV' },
  ],
};

// Exercise the actual handler without binding a LAN port or contacting a TV.
async function get(server, overrides = {}) {
  const req = {
    socket: { remoteAddress: config.TV_IP },
    method: 'GET',
    url: '/solar.json',
    ...overrides,
  };
  const response = {};
  const [handle] = server.listeners('request');
  await handle(req, {
    writeHead(status) {
      response.status = status;
      return this;
    },
    end(body) {
      if (body) response.data = JSON.parse(body);
    },
  });
  return response;
}

test('solar feed restricts access, shares refreshes and sends only aggregate MI readings', async (t) => {
  t.mock.timers.enable({ apis: ['Date'], now: sample.updatedAt * 1000 });
  const requests = [];
  const server = createBridge(config, async (url, options) => {
    requests.push({ url, ...options, body: JSON.parse(options.body) });
    return Response.json(url.includes('/token?') ? login : device);
  });
  for (const request of [
    { method: 'POST' },
    { url: '/solar.json?sn=other' },
    { socket: { remoteAddress: '192.168.1.12' } },
  ]) {
    assert.deepEqual(await get(server, request), { status: 404 });
  }
  assert.equal(requests.length, 0);
  const expected = { status: 200, data: sample };
  assert.deepEqual(await Promise.all([get(server), get(server)]), [expected, expected]);
  assert.equal(requests.length, 2);
  const [auth, reading] = requests;
  assert.equal(
    auth.url,
    'https://globalapi.solarmanpv.com/account/v1.0/token?appId=example&language=en',
  );
  assert.deepEqual(auth.body, {
    email: config.SOLARMAN_EMAIL,
    appSecret: config.SOLARMAN_APP_SECRET,
    password: 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
  });
  assert.equal(reading.url, 'https://globalapi.solarmanpv.com/device/v1.0/currentData?language=en');
  assert.deepEqual(reading.body, { deviceSn: config.SOLARMAN_SN });
  assert.equal(reading.headers.Authorization, 'bearer example-token');
  assert.equal(auth.signal, reading.signal);
  assert.ok(requests.every((req) => req.method === 'POST' && req.redirect === 'error'));
  t.mock.timers.tick(300_000);
  await get(server);
  assert.equal(requests.length, 3);
  t.mock.timers.tick(900_000);
  await get(server);
  assert.equal(requests.length, 5);
});

test('solar feed rejects bad configuration and malformed results without serving false zeroes', async (t) => {
  for (const bad of [
    { BRIDGE_IP: '0.0.0.0' },
    { TV_IP: 'example.org' },
    { SOLARMAN_SN: '' },
    { SOLARMAN_REGION: 'unknown' },
  ]) {
    assert.throws(() => createBridge({ ...config, ...bad }));
  }
  t.mock.method(console, 'warn', () => {});
  for (const bad of [
    { success: false },
    { deviceSn: 'other' },
    { collectionTime: null },
    { dataList: [] },
    { dataList: [{ key: 'APo_t1', value: '123', unit: 'kW' }] },
    { dataList: [{ key: 'APo_t1', value: ' ', unit: 'W' }] },
    { extra: 'x'.repeat(65536) },
  ]) {
    let calls = 0;
    const server = createBridge(config, async () =>
      Response.json(++calls === 1 ? login : { ...device, ...bad }),
    );
    assert.deepEqual(await get(server), { status: 502 });
    assert.deepEqual(await get(server), { status: 502 });
    assert.equal(calls, 2);
  }
  for (const [deviceState, status] of [
    [2, 'alarm'],
    [3, 'offline'],
  ]) {
    const server = createBridge(config, async (url) =>
      Response.json(url.includes('/token?') ? login : { ...device, deviceState, dataList: [] }),
    );
    assert.deepEqual(await get(server), {
      status: 200,
      data: { status, updatedAt: sample.updatedAt },
    });
  }
});
