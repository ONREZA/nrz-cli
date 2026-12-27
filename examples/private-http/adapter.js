// Run only in the opted-in, protected preview. Never accept a destination from the request.
import { get } from "node:http";

const MAX_BODY = 4 * 1024 * 1024;
const MAX_REQUEST = 16 * 1024;
const UUID = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/;
const DENY = () =>
  new Response(null, { status: 403, headers: { "cache-control": "no-store" } });

function readPrivate(hostname, port, path, signal) {
  return new Promise((resolve, reject) => {
    const req = get(
      {
        hostname,
        port,
        path,
        signal,
        agent: false,
        headers: { "accept-encoding": "identity" },
      },
      async (response) => {
        try {
          const chunks = [];
          let size = 0;
          for await (const chunk of response) {
            size += chunk.length;
            if (size > MAX_BODY) throw Error("response too large");
            chunks.push(chunk);
          }
          const status = response.statusCode;
          if (status < 200 || status > 599 || (status >= 300 && status < 400))
            throw Error("invalid response");
          resolve(
            new Response(
              [204, 205].includes(status) ? null : Buffer.concat(chunks),
              {
                status,
                headers: {
                  "x-dev-read": "1",
                  "cache-control": "no-store",
                  "content-type":
                    response.headers["content-type"] ??
                    "application/octet-stream",
                  "content-security-policy": "sandbox; default-src 'none'",
                  "x-content-type-options": "nosniff",
                },
              },
            ),
          );
        } catch (error) {
          reject(error);
        }
      },
    );
    req.on("error", reject);
  });
}

export function createAdapter(env, consume = fetch, read = readPrivate) {
  const {
    NRZ_DEPLOYMENT_ID: adapterDeploymentId,
    NRZ_PROJECT_ID: project,
    NRZ_ENVIRONMENT_ID: environmentId,
    DEV_CONNECT_DNS_TOKEN: dnsToken,
    DEV_CONNECT_LAYER: adapterLayerName,
  } = env;
  const port = Number(env.DEV_CONNECT_PORT);
  if (
    ![adapterDeploymentId, project, environmentId].every((value) =>
      UUID.test(value),
    ) ||
    !/^[0-9a-f]{32}$/.test(dnsToken) ||
    !adapterLayerName ||
    !Number.isInteger(port) ||
    port < 1 ||
    port > 65535 ||
    env.DEV_CONNECT_TEST_ENVIRONMENT_ID !== environmentId
  )
    throw Error("invalid test adapter scope");
  const url = `https://api.onreza.ru/v1/projects/${project}/dev-connect/consume`;
  const hostname = `ep-${dnsToken}.compute.private.onreza.ru`;
  return async (request) => {
    if (
      request.method !== "POST" ||
      new URL(request.url).pathname !== "/_nrz/read" ||
      request.headers.has("upgrade") ||
      request.headers.get("content-type") !== "application/json"
    )
      return DENY();
    try {
      const { proof, path } = await request.json();
      if (
        !UUID.test(proof) ||
        typeof path !== "string" ||
        path.length > 8192 ||
        !/^\/(?!\/)[!-~]*$/.test(path) ||
        /[\\#]/.test(path)
      )
        return DENY();
      const signal = AbortSignal.any([
        request.signal,
        AbortSignal.timeout(10000),
      ]);
      const reply = await consume(url, {
        method: "POST",
        signal,
        redirect: "error",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          environmentId,
          adapterDeploymentId,
          adapterLayerName,
          dnsToken,
          port,
          path,
          proof,
        }),
      });
      if (reply.status !== 200 || (await reply.json()).allowed !== true)
        return DENY();
      return await read(hostname, port, path, signal);
    } catch {
      return DENY();
    }
  };
}

if (import.meta.main)
  Bun.serve({
    port: Number(process.env.PORT),
    maxRequestBodySize: MAX_REQUEST,
    fetch: createAdapter(process.env),
  });
