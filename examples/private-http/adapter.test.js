import { test, expect } from "bun:test";
import { createAdapter } from "./adapter.js";
const env = {
  NRZ_DEPLOYMENT_ID: crypto.randomUUID(),
  NRZ_PROJECT_ID: crypto.randomUUID(),
  NRZ_ENVIRONMENT_ID: crypto.randomUUID(),
  DEV_CONNECT_DNS_TOKEN: "a".repeat(32),
  DEV_CONNECT_LAYER: "adapter",
  DEV_CONNECT_PORT: "8000",
};
env.DEV_CONNECT_TEST_ENVIRONMENT_ID = env.NRZ_ENVIRONMENT_ID;
const proof = crypto.randomUUID();
function request(path, method = "POST") {
  return new Request("https://preview.example.org/_nrz/read", {
    method,
    headers: {
      "content-type": "application/json",
      cookie: "secret",
      authorization: "private",
    },
    body: JSON.stringify({ proof, path, host: "example.org", port: 22 }),
  });
}
test("private adapter refuses an unconfigured environment or external host", () => {
  expect(() =>
    createAdapter({
      ...env,
      DEV_CONNECT_TEST_ENVIRONMENT_ID: crypto.randomUUID(),
    }),
  ).toThrow();
  expect(() =>
    createAdapter({ ...env, DEV_CONNECT_DNS_TOKEN: "127.0.0.1" }),
  ).toThrow();
});
test("only the fixed private endpoint receives one authorized GET", async () => {
  const checks = [],
    reads = [];
  const adapter = createAdapter(
    env,
    async (url, init) => {
      checks.push({ url, headers: init.headers, body: JSON.parse(init.body) });
      return Response.json({ allowed: checks.length === 1 });
    },
    async (host, port, path) => {
      reads.push([host, port, path]);
      return new Response("read");
    },
  );
  for (const path of ["https://host/path", "//host/", "/\\evil", "/foo\r\nbar"])
    expect((await adapter(request(path))).status).toBe(403);
  expect((await adapter(request("/", "PUT"))).status).toBe(403);
  expect(checks).toHaveLength(0);
  expect(await (await adapter(request("/status?x=1"))).text()).toBe("read");
  expect((await adapter(request("/status?x=1"))).status).toBe(403);
  expect(checks[0]).toEqual({
    url: `https://api.onreza.ru/v1/projects/${env.NRZ_PROJECT_ID}/dev-connect/consume`,
    headers: { "content-type": "application/json" },
    body: {
      proof,
      path: "/status?x=1",
      adapterDeploymentId: env.NRZ_DEPLOYMENT_ID,
      environmentId: env.NRZ_ENVIRONMENT_ID,
      adapterLayerName: "adapter",
      dnsToken: env.DEV_CONNECT_DNS_TOKEN,
      port: 8000,
    },
  });
  expect(reads).toEqual([
    [
      `ep-${env.DEV_CONNECT_DNS_TOKEN}.compute.private.onreza.ru`,
      8000,
      "/status?x=1",
    ],
  ]);
});
